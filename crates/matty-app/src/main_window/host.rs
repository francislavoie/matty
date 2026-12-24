//! What the main window answers its own way of what its channel, its panes
//! and the pop-outs ask for; the rest is [`WindowHost`]'s.

use gpui_kit::{App, Context, Entity, SharedString, Task, Window};

use super::{
    ConnectionState, Listing, MEMBERS_AT_OPEN, MainWindow, VIEW_DEBOUNCE, download_folder,
};
use crate::attachments::{Downloads, FileDownload, RecentDownloads};
use crate::channel::{ChannelEvent, ChannelView, RemindAt};
use crate::later::Later as _;
use crate::live::{Live, TypingLeft};
use crate::right_pane::{RightPaneContent, RightPaneEvent, RightPaneView};
use crate::surface::{PostEvent, PostHost as _};
use crate::ui::toast::{Notice, ToastState};
use crate::window_host::{Outgoing, WindowHost};

impl WindowHost for MainWindow {
    fn live(&self) -> Option<&Live> {
        self.live.as_ref()
    }

    fn live_mut(&mut self) -> Option<&mut Live> {
        self.live.as_mut()
    }

    fn toasts(&self) -> &Entity<ToastState> {
        &self.toasts
    }

    fn account_key(&self, cx: &App) -> Option<String> {
        crate::settings::get(cx)
            .account
            .as_ref()
            .map(|account| account.data_key())
    }

    /// What the view shows, whose composer and messages the event came
    /// from: while a switch holds the previous channel on screen, the
    /// sidebar has already moved on (`PendingOpen`).
    fn channel_of(&self, view: &Entity<ChannelView>, cx: &App) -> Option<SharedString> {
        view.read(cx).model().map(|model| model.id.clone())
    }

    fn fallback_channel(&self) -> Option<SharedString> {
        self.selected_channel.clone()
    }

    fn asked_public_link(&mut self) -> &mut Option<SharedString> {
        &mut self.asked_public_link
    }

    fn pdf_waiters(&mut self) -> &mut Vec<crate::window_host::PdfWaiter> {
        &mut self.pdf_waiters
    }

    fn typing_task(&mut self) -> &mut Option<Task<()>> {
        &mut self._typing_task
    }

    fn refused_offline(&mut self, action: &'static str, cx: &mut Context<Self>) -> bool {
        let offline = self.connection == ConnectionState::Offline;
        if offline {
            self.say_offline(action, cx);
        }
        offline
    }

    /// Quiet for an action the user did not ask for (#163).
    fn say_offline(&mut self, action: &'static str, cx: &mut Context<Self>) {
        let Some((title, text)) = crate::offline::notice(action) else {
            return;
        };
        let notice = Notice::new(title)
            .description(text)
            .timeout(std::time::Duration::from_secs(8))
            .cancel("Dismiss");
        self.show_notice(format!("offline.{action}"), notice, cx);
    }

    fn say_link_failed(&mut self, cx: &mut Context<Self>) {
        self.push_error(
            "Couldn't copy the link. Try again once you're connected.",
            cx,
        );
    }

    fn remind_without_sync(&mut self, at: RemindAt, cx: &mut Context<Self>) {
        if crate::preview::enabled() {
            return self.reminder_set(at, cx);
        }
        self.push_error(
            "Couldn't set the reminder. Try again once you're connected.",
            cx,
        );
    }

    fn text_kept(&mut self, cx: &mut Context<Self>) {
        self.watch_awaited(cx);
        self.time_nudges(cx);
        self.refresh_drafts(cx);
    }

    fn hold_send(&mut self, send: &Outgoing<'_>, cx: &mut Context<Self>) -> String {
        crate::edit_undo::dismiss(cx);
        if !send.files.is_empty() {
            return String::new();
        }
        self.hold_for_undo(
            send.channel.clone().into(),
            send.root.clone(),
            send.text,
            cx,
        )
    }

    fn channel_changed(&mut self, cx: &mut Context<Self>) {
        self.refresh_channel_info(cx);
    }

    fn show_update(
        &mut self,
        update: crate::live::Update,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_update(update, window, cx);
    }

    /// Opens a link clicked in a message or pasted into the switcher.
    fn open_link(&mut self, url: SharedString, window: &mut Window, cx: &mut Context<Self>) {
        self.go_to_link(&url, true, window, cx);
        if crate::meetings::provider(&url).is_some() {
            self.offer_meeting_status(cx);
        }
    }

    fn open_in_browser(&mut self, post_id: &str, cx: &mut Context<Self>) {
        match self.permalink(post_id) {
            Some(link) => cx.open_url(&link),
            None => self.push_error(
                "Couldn't open the message. Try again once you're connected.",
                cx,
            ),
        }
    }

    fn copy_link(&mut self, post_id: &str, cx: &mut Context<Self>) {
        let link = self.permalink(post_id);
        let shown = self.shown_channel(cx);
        // A private message's link, to ask before it goes elsewhere (#2035).
        let private = self.live.as_ref().and_then(|live| {
            let channel = live
                .post_channel(post_id)
                .or_else(|| shown.as_ref().map(|id| id.to_string()))?;
            let name = live.private_channel_name(&channel)?;
            Some((channel, name))
        });
        if let Some((channel, name)) = private {
            crate::channel::remember_private_link(post_id, channel, name, cx);
        }
        self.copy_found_link(link, cx);
    }

    /// Marks the channel unread from `post` on, here and on the server.
    fn mark_unread(&mut self, post: &str, cx: &mut Context<Self>) {
        let action = "mark unread"; // i18n-ignore: an action key
        if self.refused_offline(action, cx) {
            return;
        }
        if let Some(live) = &self.live {
            live.send(matty_sync::Command::MarkUnread {
                post_id: post.to_string(),
            });
            if live.unread_in_thread(post) {
                return;
            }
        }
        // A reply in the thread pane may be from another channel than the
        // open one.
        let channel = self
            .live
            .as_ref()
            .and_then(|live| live.post_channel(post))
            .map(SharedString::from)
            .or_else(|| self.shown_channel(cx));
        if let Some(id) = channel {
            self.show_unread(id, cx);
        }
    }

    fn acknowledge(&mut self, post: &SharedString, acknowledged: bool, cx: &mut Context<Self>) {
        let action = if acknowledged {
            "acknowledge"
        } else {
            "remove acknowledgement"
        };
        if self.refused_offline(action, cx) {
            return;
        }
        if acknowledged {
            self.persistent.stop(post.as_ref());
        }
        self.send(matty_sync::Command::Acknowledge {
            post_id: post.to_string(),
            acknowledged,
        });
    }

    /// Checks again a second after a post arrives in the open channel, so a
    /// burst of posts views the channel once.
    fn view_later(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._view_task = Some(cx.after_in(VIEW_DEBOUNCE, window, move |this, window, cx| {
            this.view_if_seen(window, cx)
        }));
    }

    /// A composer's draft changed: sync stores it and the sidebar follows.
    fn save_draft(&mut self, save: &crate::composer_draft::DraftSave, cx: &mut Context<Self>) {
        if let Some(live) = &self.live {
            live.save_draft(save);
        }
        self.refresh_drafts(cx);
    }

    /// Sends an edit, then offers Undo beside the message
    /// (`edit_undo`), which puts the text (and, when the edit changed
    /// them, the files) back as the server had them.
    fn save_edit(
        &mut self,
        post: &SharedString,
        text: &SharedString,
        file_ids: Option<Vec<String>>,
        uploads: &[SharedString],
        cx: &mut Context<Self>,
    ) {
        // A new edit is the user moving on from the last one's Undo.
        crate::edit_undo::dismiss(cx);
        let Some(live) = &mut self.live else {
            if crate::preview::enabled() {
                self.offer_preview_edit_undo(post, cx);
            }
            return;
        };
        let before = live.post_content(post);
        let file_ids = live.edit_files(file_ids, uploads);
        let files_changed = file_ids.is_some();
        live.send(matty_sync::Command::EditPost {
            post_id: post.to_string(),
            message: text.to_string(),
            file_ids: file_ids.clone(),
        });
        // A post still in the outbox has no server text to go back to.
        let Some(before) = before else {
            return;
        };
        if before.0 == text.as_ref() && !files_changed {
            return;
        }
        // What this edit leaves on the server: its text, and its files when
        // it changed them.
        let saved = (
            text.to_string(),
            file_ids.unwrap_or_else(|| before.1.clone()),
        );
        let restore = matty_sync::Command::EditPost {
            post_id: post.to_string(),
            message: before.0.clone(),
            file_ids: files_changed.then(|| before.1.clone()),
        };
        let view = cx.weak_entity();
        let post_id = post.to_string();
        crate::edit_undo::offer(
            post.clone(),
            move |cx| {
                view.update(cx, |this, _| {
                    let Some(live) = &this.live else {
                        return;
                    };
                    let current = live.post_content(&post_id);
                    if crate::edit_undo::may_restore(current.as_ref(), &before, &saved) {
                        live.send(restore);
                    }
                })
                .ok();
            },
            cx,
        );
    }

    /// The channel's tray or the thread reply's, by id.
    fn set_upload_status(
        &mut self,
        id: &str,
        status: crate::attachments::AttachmentStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if id.starts_with(crate::right_pane::UPLOAD_PREFIX) {
            self.right_pane.update(cx, |view, cx| {
                view.set_upload_status(id, status, window, cx)
            });
        } else {
            self.channel.update(cx, |view, cx| {
                view.set_upload_status(id, status, window, cx)
            });
        }
    }

    fn set_upload_queued(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if id.starts_with(crate::right_pane::UPLOAD_PREFIX) {
            self.right_pane
                .update(cx, |view, cx| view.set_upload_queued(id, window, cx));
        } else {
            self.channel
                .update(cx, |view, cx| view.set_upload_queued(id, window, cx));
        }
    }

    fn set_download(
        &mut self,
        file_id: SharedString,
        state: crate::attachments::FileDownload,
        cx: &mut Context<Self>,
    ) {
        crate::attachments::Downloads::set(cx, file_id, state);
        self.channel.update(cx, |_, cx| cx.notify());
        self.right_pane.update(cx, |_, cx| cx.notify());
    }

    /// A file already saved opens again from where it went, and one on its
    /// way is left to arrive (#151).
    fn download_file(&mut self, file_id: &SharedString, cx: &mut Context<Self>) {
        match Downloads::get(cx, file_id) {
            Some(FileDownload::Saved(path)) if path.exists() => {
                let path = path.clone();
                self.open_saved(path, cx);
            }
            _ if self.live.is_some() => self.start_download(file_id, cx),
            _ => {
                // Preview has no server: show the card and toast a finished
                // download would.
                if let Some(name) = crate::preview::file_name(file_id) {
                    RecentDownloads::started(cx, file_id.clone(), name.clone().into());
                    let path = download_folder(None).join(name);
                    self.set_download(file_id.clone(), FileDownload::Saved(path.clone()), cx);
                    self.push_download_toast(&path, cx);
                }
            }
        }
    }

    fn typing_ended(&mut self, (names, thread, elsewhere): TypingLeft, cx: &mut Context<Self>) {
        if let Some(typing) = elsewhere {
            self.sidebar
                .update(cx, |sidebar, cx| sidebar.set_typing(typing, cx));
        }
        if let Some(names) = names {
            self.channel
                .update(cx, |view, cx| view.set_typing(names, cx));
        }
        if let Some(names) = thread {
            self.right_pane
                .update(cx, |pane, cx| pane.set_typing(names, cx));
        }
    }

    fn heed_channel_event(
        &mut self,
        here: Option<&SharedString>,
        event: &ChannelEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(here) = here else {
            return;
        };
        match event {
            // The mistyped mention check (#1853) needs the whole member
            // list: ask for it once as a mention is typed.
            ChannelEvent::Post(PostEvent::SuggestPeople(_)) => {
                if let Some(live) = &self.live
                    && !live.members_loaded()
                    && self.members_asked.as_ref() != Some(here)
                    && self
                        .channel
                        .read(cx)
                        .model()
                        .is_some_and(|model| model.members <= MEMBERS_AT_OPEN)
                {
                    self.members_asked = Some(here.clone());
                    live.load_members(here);
                }
            }
            ChannelEvent::Rename { name, .. } => self.rename_row(here, name.clone(), cx),
            // A mute chosen here replaces a timed one.
            ChannelEvent::SetNotifications { .. } => self.set_mute_end(here, None, cx),
            _ => {}
        }
    }

    /// "Reply and send to the channel" (#2029): the same text, at the
    /// channel's top level.
    fn also_reply_to(&mut self, name: &SharedString, reply: &Outgoing<'_>, cx: &mut Context<Self>) {
        let (channel, text) = (reply.channel.clone().into(), reply.text.to_string());
        self.send_also_to(channel, name.clone(), text, !reply.files.is_empty(), cx);
    }

    /// What a channel view asks for: the main pane's, or what a split pane
    /// or pop-out leaves to the main window. It is about `view`'s channel,
    /// never the main pane's.
    fn own_channel_event(
        &mut self,
        view: &Entity<ChannelView>,
        event: &ChannelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(here) = self.channel_of(view, cx) else {
            return;
        };
        match event {
            ChannelEvent::OpenThread(post_id) => {
                self.open_thread(post_id.clone(), cx);
                self.right_pane.update(cx, |pane, cx| pane.focus_reply(cx));
            }
            ChannelEvent::OpenThreadWindow(root) => self.pop_out_thread(root.clone(), None, cx),
            ChannelEvent::ReplyWith { root, text } => {
                self.open_thread(root.clone(), cx);
                self.right_pane.update(cx, |pane, cx| {
                    pane.reply_with(root.clone(), text.to_string(), cx);
                    pane.focus_reply(cx);
                });
            }
            ChannelEvent::OpenPinned => self.show_pinned(cx),
            ChannelEvent::OpenFiles => self.show_channel_files(cx),
            ChannelEvent::Post(PostEvent::OpenEditHistory(post)) => {
                self.show_edit_history(post, cx)
            }
            ChannelEvent::OpenInfo => self.show_channel_info(cx),
            ChannelEvent::Post(PostEvent::OpenScheduled) => self.show_scheduled(cx),
            ChannelEvent::Post(PostEvent::OpenDirect { user_id, .. }) => {
                self.open_direct(user_id.clone(), window, cx)
            }
            ChannelEvent::OpenPermalink { channel, post } => {
                self.open_permalink(channel.clone(), post.clone(), window, cx);
            }
            ChannelEvent::OpenNextUnread => {
                self.step_unread(crate::sidebar::Step::Next, window, cx);
                // The button would keep the focus and take the next Space
                // as another press.
                if !self.threads_open {
                    self.channel
                        .update(cx, |channel, cx| channel.focus_composer(window, cx));
                }
            }
            ChannelEvent::SendHeldNow => {
                self.send_held(|held| held.channel_id == here.as_ref(), cx)
            }
            ChannelEvent::SearchHere => self.search_in(&here, window, cx),
            ChannelEvent::SearchMineHere => self.search_mine(Some(&here), window, cx),
            ChannelEvent::SearchMentionsHere => self.search_mentions(&here, window, cx),
            ChannelEvent::SearchDay(day) => self.search_day(&here, day, window, cx),
            ChannelEvent::ThreadsHere => self.threads_in(&here, cx),
            ChannelEvent::SavedHere => self.show_saved_in(&here, cx),
            ChannelEvent::CreateLike => self.create_like(view, window, cx),
            ChannelEvent::PickAlsoSend => {
                self.also_from = Some(view.downgrade());
                let switcher = self.switcher.clone();
                window.on_next_frame(move |window, cx| {
                    let pick = crate::switcher::Pick::AlsoSend(here);
                    switcher.update(cx, |switcher, cx| switcher.open_to(pick, window, cx));
                });
            }
            ChannelEvent::AlsoSend {
                channel,
                name,
                text,
                files,
            } => self.send_also_to(channel.clone(), name.clone(), text.to_string(), *files, cx),
            ChannelEvent::ManageMembers => {
                self.show_info_of(view, cx);
                self.right_pane
                    .update(cx, |pane, cx| pane.manage_members(here, cx));
            }
            ChannelEvent::SetMuted(muted) => {
                self.set_muted(here, *muted, cx);
                view.update(cx, |view, cx| view.set_muted(*muted, cx));
            }
            ChannelEvent::MuteFor(choice) => {
                self.mute_for(here, *choice, cx);
                view.update(cx, |view, cx| view.set_muted(true, cx));
            }
            ChannelEvent::NewCategory => {
                self.categories
                    .update(cx, |dialogs, cx| dialogs.create(Some(here), window, cx));
            }
            ChannelEvent::SwapPanes => self.swap_panes(window, cx),
            ChannelEvent::ClosePane => self.close_main_pane(window, cx),
            ChannelEvent::Post(PostEvent::ReplyPrivately {
                user_id,
                post,
                quote,
            }) => self.reply_privately(user_id.clone(), post, quote, window, cx),
            ChannelEvent::Post(PostEvent::ViewProfile(profile)) => self.view_profile(profile, cx),
            ChannelEvent::Post(PostEvent::AddToChannel(profile)) => {
                self.pick_channel_for(profile, window)
            }
            ChannelEvent::Schedule {
                text,
                files,
                at,
                priority,
                weeks,
            } => {
                // The last first, so the toast names the first time; files
                // go with the first only, as one file belongs to one post.
                for time in crate::scheduled::weekly(*at, *weeks).into_iter().rev() {
                    let files: &[SharedString] = if time == *at { files } else { &[] };
                    self.schedule_message(
                        here.to_string(),
                        String::new(),
                        (text, files, time),
                        priority.clone(),
                        cx,
                    );
                }
            }
            ChannelEvent::WantChannels => {
                if let Some(live) = &self.live
                    && let Some(team) = live.team()
                    && self.others_asked.as_deref() != Some(team)
                {
                    self.others_asked = Some(team.into());
                    live.send(matty_sync::Command::Browse {
                        team_id: team.to_string(),
                    });
                }
            }
            ChannelEvent::ToggleFavorite(favorite) => {
                self.set_favorite(here, *favorite, cx);
                self.refresh_channel_info(cx);
            }
            ChannelEvent::ExtendGroup(people) => {
                self.new_message(window, cx);
                let people = people.clone();
                self.new_message
                    .update(cx, |view, cx| view.open_with(people, window, cx));
            }
            ChannelEvent::InvitePeople => self.invite_to_current_team(window, cx),
            ChannelEvent::MarkRead => {
                self.mark_open_channel_read(cx);
            }
            ChannelEvent::Leave => self.leave_channel(here, window, cx),
            ChannelEvent::Archive => self.archive_channel(here, window, cx),
            ChannelEvent::Close => self.close_direct(here, window, cx),
            ChannelEvent::Post(PostEvent::Slash(request)) => self.slash(request, window, cx),
            ChannelEvent::Post(PostEvent::Forward(post)) => {
                self.start_forward(post.clone(), window, cx)
            }
            ChannelEvent::ForwardMany(posts) => self.start_forward_many(posts, window, cx),
            ChannelEvent::Post(PostEvent::MoveThread(post)) => {
                self.start_move_thread(post.clone(), window, cx)
            }
            ChannelEvent::Post(PostEvent::MoveMine(post)) => {
                self.start_move_mine(post.clone(), window, cx)
            }
            ChannelEvent::MoveIntoThread { post, root } => {
                self.move_into_thread(post.clone(), root.clone(), cx)
            }
            ChannelEvent::NotifyOnly(id, name) => {
                self.toggle_notify_only(id.clone(), name.clone(), cx);
                view.update(cx, |view, cx| view.rebuild_header_menu(cx));
            }
            ChannelEvent::RemindAbout(id, name) => {
                let (id, name) = (id.clone(), name.clone());
                self.memo
                    .update(cx, |memo, cx| memo.open_for_channel(id, name, window, cx));
            }
            ChannelEvent::Post(PostEvent::Flag(target)) => {
                self.start_flag(target.clone(), window, cx)
            }
            ChannelEvent::Post(PostEvent::Burn(request)) => self.burn_request(request, window, cx),
            _ => crate::window_host::unanswered(),
        }
    }

    /// What the right pane, or the Threads view's thread beside its list,
    /// asks for.
    fn own_pane_event(
        &mut self,
        pane: &Entity<RightPaneView>,
        event: &RightPaneEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            RightPaneEvent::Post(PostEvent::OpenScheduled) => self.show_scheduled(cx),
            RightPaneEvent::Close if pane == self.threads.read(cx).detail() => {
                self.close_thread_detail(cx);
            }
            RightPaneEvent::Close => {
                self.leave_thread();
                self.right_pane_open = false;
                cx.notify();
            }
            RightPaneEvent::ToggleExpand => self.toggle_right_pane_expanded(cx),
            RightPaneEvent::Search(query) => self.search(query.clone(), window, cx),
            RightPaneEvent::SearchMine => self.search_mine(None, window, cx),
            RightPaneEvent::SaveMentionList { name, ids, partial } => {
                self.offer_mention_list(name, ids, *partial, window, cx);
            }
            RightPaneEvent::SearchScope { all, query } => {
                if let Some(live) = self.live.as_mut() {
                    live.set_search_all_teams(*all);
                }
                self.search(query.clone(), window, cx);
            }
            RightPaneEvent::PopOut(root) => self.pop_out_pane_thread(pane, root, cx),
            RightPaneEvent::PopOutListing(listing) => self.pop_out_listing(*listing, cx),
            RightPaneEvent::SaveResults(saved) => self.save_search_results(saved, cx),
            RightPaneEvent::ContinueInChannel { channel, quote } => {
                self.continue_in_channel(channel.clone(), quote, window, cx)
            }
            RightPaneEvent::SetSaved { post, saved } => {
                let action = if *saved {
                    "save message"
                } else {
                    "unsave message"
                };
                if !self.refused_offline(action, cx)
                    && let Some(live) = self.live.as_mut()
                {
                    live.set_saved(post, *saved);
                    let listed =
                        matches!(pane.read(cx).content(), Some(RightPaneContent::Saved(_)));
                    if !*saved && listed {
                        self.offer_undo_listing(post.clone(), Listing::Saved, cx);
                    }
                }
            }
            RightPaneEvent::SetPinned { post, pinned } => {
                let action = if *pinned {
                    "pin message"
                } else {
                    "unpin message"
                };
                if !self.refused_offline(action, cx)
                    && let Some(live) = self.live.as_mut()
                {
                    live.set_pinned(post, *pinned);
                    let listed = matches!(
                        pane.read(cx).content(),
                        Some(RightPaneContent::Pinned { .. })
                    );
                    if !*pinned && listed {
                        self.offer_undo_listing(post.clone(), Listing::Pinned, cx);
                    }
                }
            }
            RightPaneEvent::Post(PostEvent::Forward(post)) => {
                self.start_forward(post.clone(), window, cx)
            }
            RightPaneEvent::SearchDay { channel, day } => self.search_day(channel, day, window, cx),
            RightPaneEvent::Post(PostEvent::MoveThread(post)) => {
                self.start_move_thread(post.clone(), window, cx)
            }
            RightPaneEvent::Post(PostEvent::MoveMine(post)) => {
                self.start_move_mine(post.clone(), window, cx)
            }
            RightPaneEvent::Post(PostEvent::Flag(target)) => {
                self.start_flag(target.clone(), window, cx)
            }
            RightPaneEvent::SearchMore => {
                if let Some(model) = self.live.as_mut().and_then(|live| live.search_more()) {
                    self.right_pane
                        .update(cx, |pane, cx| pane.set_search(model, window, cx));
                }
            }
            RightPaneEvent::Post(PostEvent::Burn(request)) => {
                self.burn_request(request, window, cx)
            }
            // A channel info action names its channel. Those that open
            // something on the channel view run only while the view shows
            // that channel; a stale one does nothing.
            RightPaneEvent::OpenPinned(id) => {
                if self.shown_channel(cx).as_ref() == Some(id) {
                    self.show_pinned(cx);
                }
            }
            RightPaneEvent::Post(PostEvent::OpenEditHistory(post)) => {
                self.show_edit_history(post, cx)
            }
            RightPaneEvent::RestoreVersion {
                post,
                text,
                current,
            } => self.restore_version(post.clone(), text, current.clone(), cx),
            RightPaneEvent::Post(PostEvent::AddToChannel(profile)) => {
                self.pick_channel_for(profile, window)
            }
            RightPaneEvent::OpenChannelFiles(id) => {
                if self.shown_channel(cx).as_ref() == Some(id) {
                    self.show_channel_files(cx);
                }
            }
            RightPaneEvent::OpenChannelNotifications(id) => {
                self.in_info_view(id, window, cx, |view, window, cx| {
                    view.open_notifications(window, cx)
                })
            }
            RightPaneEvent::AddMembers(id) => {
                self.in_info_view(id, window, cx, |view, window, cx| {
                    view.open_add_members(window, cx)
                })
            }
            RightPaneEvent::EditChannel(id, field) => {
                self.in_info_view(id, window, cx, |view, window, cx| {
                    view.edit_channel(*field, window, cx)
                })
            }
            RightPaneEvent::ChannelTask(id, task) => {
                self.in_info_view(id, window, cx, |view, window, cx| {
                    view.run_task(*task, window, cx)
                })
            }
            RightPaneEvent::RemoveMember {
                channel_id,
                user_id,
            } => {
                if let Some((profiles, admins)) = self
                    .live
                    .as_mut()
                    .and_then(|live| live.remove_member(channel_id, user_id))
                {
                    self.set_members(profiles, admins, cx);
                } else if let Some(view) = self.info_view(channel_id, cx)
                    && let Some(mut profiles) =
                        view.read(cx).model().map(|model| model.profiles.clone())
                {
                    // Another pane's channel: its own sync says so in a moment.
                    profiles.retain(|profile| profile.user_id != *user_id);
                    self.right_pane
                        .update(cx, |pane, cx| pane.set_profiles(profiles.clone(), cx));
                    view.update(cx, |view, cx| view.set_profiles(profiles, cx));
                }
            }
            RightPaneEvent::Post(PostEvent::OpenDirect { user_id, .. }) => {
                self.open_direct(user_id.clone(), window, cx)
            }
            RightPaneEvent::Post(PostEvent::ReplyPrivately {
                user_id,
                post,
                quote,
            }) => self.reply_privately(user_id.clone(), post, quote, window, cx),
            RightPaneEvent::Post(PostEvent::ViewProfile(profile)) => self.view_profile(profile, cx),
            RightPaneEvent::Mention(username) => {
                let text = format!("@{username} ");
                self.channel
                    .update(cx, |channel, cx| channel.insert_text(text, window, cx));
            }
            RightPaneEvent::ToggleFavorite { channel, favorite } => {
                self.set_favorite(channel.clone(), *favorite, cx);
            }
            RightPaneEvent::ToggleMute { channel, muted } => {
                let muted = *muted;
                self.set_mute_end(channel, None, cx);
                self.send(matty_sync::Request::SetChannelNotifications {
                    channel_id: channel.to_string(),
                    props: std::collections::HashMap::from([(
                        "mark_unread".to_string(),
                        if muted { "mention" } else { "all" }.to_string(),
                    )]),
                });
                if let Some(view) = self.info_view(channel, cx) {
                    view.update(cx, |view, cx| view.set_muted(muted, cx));
                }
            }
            RightPaneEvent::Jump { channel, post } => {
                let root = self
                    .live
                    .as_ref()
                    .and_then(|live| live.collapsed_root(post));
                match root {
                    // The channel shows roots only: go to the root and open
                    // its thread, as the web app does.
                    Some(root) => {
                        let root: SharedString = root.into();
                        self.open_permalink(channel.clone(), root.clone(), window, cx);
                        self.open_thread(root, cx);
                    }
                    None => {
                        // From the thread's own header: the thread stays
                        // open beside its channel.
                        let open = self.live.as_ref().and_then(|live| live.open_thread_root())
                            == Some(post.as_ref());
                        self.open_permalink(channel.clone(), post.clone(), window, cx);
                        if open {
                            self.open_thread(post.clone(), cx);
                        }
                    }
                }
            }
            RightPaneEvent::Leave(channel) => self.leave_channel(channel.clone(), window, cx),
            RightPaneEvent::Schedule {
                channel,
                root,
                text,
                files,
                at,
            } => self.schedule_message(
                channel.to_string(),
                root.to_string(),
                (text, files, *at),
                None,
                cx,
            ),
            RightPaneEvent::OpenThread(root) => self.open_thread(root.clone(), cx),
            RightPaneEvent::Back => {
                if let Some(live) = &mut self.live {
                    live.close_thread();
                }
            }
            RightPaneEvent::Post(PostEvent::Slash(request)) => self.slash(request, window, cx),
            _ => crate::window_host::unanswered(),
        }
    }
}

impl MainWindow {
    fn view_profile(&mut self, profile: &crate::profile::UserProfile, cx: &mut Context<Self>) {
        if let Some(live) = &self.live {
            live.want_profile_attributes(&profile.user_id);
        }
        self.show_listing(RightPaneContent::Profile(profile.clone()), cx)
    }

    /// Runs `act` on the view whose channel the info pane shows, in the
    /// window that view is in.
    fn in_info_view(
        &self,
        channel: &SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
        act: impl FnOnce(&mut ChannelView, &mut Window, &mut Context<ChannelView>),
    ) {
        if let Some(view) = self.info_view(channel, cx) {
            crate::popout::in_its_window(&view, window, cx, |window, cx| {
                view.update(cx, |view, cx| act(view, window, cx));
            });
        }
    }
}
