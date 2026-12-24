//! What a pop-out or split pane answers its own way of what its channel or
//! thread asks for; the rest is [`WindowHost`]'s. Sync answers what it can
//! here; a trip elsewhere in Matty is the main window's.

use gpui_kit::{App, Context, Entity, SharedString, Task, Window};

use super::{
    Ask, Content, Host, PaneEvent, PopOutView, Target, VIEW_DEBOUNCE, open_then, open_windows,
};
use crate::attachments::{AttachmentStatus, Downloads, FileDownload};
use crate::channel::{ChannelEvent, ChannelView};
use crate::later::Later as _;
use crate::live::{Live, TypingLeft};
use crate::right_pane::{RightPaneContent, RightPaneEvent, RightPaneView};
use crate::send_online::Keep;
use crate::surface::{PostEvent, PostHost as _};
use crate::t;
use crate::ui::toast::ToastState;
use crate::window_host::{Outgoing, WindowHost, unanswered};

impl WindowHost for PopOutView {
    fn live(&self) -> Option<&Live> {
        self.live.as_ref()
    }

    fn live_mut(&mut self) -> Option<&mut Live> {
        self.live.as_mut()
    }

    fn toasts(&self) -> &Entity<ToastState> {
        &self.toasts
    }

    /// Whichever server the main window shows.
    fn account_key(&self, cx: &App) -> Option<String> {
        let me = self.live.as_ref()?.my_id();
        let settings = crate::settings::get(cx);
        let mut saved = settings.account.iter().chain(&settings.servers);
        saved
            .find(|saved| saved.server == self.server && saved.user_id == me)
            .map(|saved| saved.data_key())
    }

    fn channel_of(&self, _: &Entity<ChannelView>, _: &App) -> Option<SharedString> {
        Some(self.target.channel().clone())
    }

    fn fallback_channel(&self) -> Option<SharedString> {
        Some(self.target.channel().clone())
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
        if self.offline {
            self.say_offline(action, cx);
        }
        self.offline
    }

    fn say_offline(&mut self, action: &'static str, cx: &mut Context<Self>) {
        self.ask(Ask::Offline(action), cx);
    }

    fn say_link_failed(&mut self, cx: &mut Context<Self>) {
        self.say("copy-link", t!("notice-link-failed"), cx);
    }

    fn text_kept(&mut self, cx: &mut Context<Self>) {
        self.ask(Ask::TextKept, cx);
    }

    fn show_update(
        &mut self,
        update: crate::live::Update,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.apply_update(update, window, cx);
    }

    fn open_link(&mut self, url: SharedString, _: &mut Window, cx: &mut Context<Self>) {
        self.ask(Ask::OpenLink(url), cx);
    }

    fn mark_unread(&mut self, post_id: &str, cx: &mut Context<Self>) {
        let action = "mark unread"; // i18n-ignore: an action key
        if self.refused_offline(action, cx) {
            return;
        }
        self.send(matty_sync::Command::MarkUnread {
            post_id: post_id.to_string(),
        });
        self.kept_unread = true;
    }

    fn view_later(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self._view_task = Some(cx.after_in(VIEW_DEBOUNCE, window, move |this, window, cx| {
            this.view_if_seen(window, cx)
        }));
    }

    fn save_draft(&mut self, save: &crate::composer_draft::DraftSave, _: &mut Context<Self>) {
        if let Some(live) = &self.live {
            live.save_draft(save);
        }
    }

    fn save_edit(
        &mut self,
        post: &SharedString,
        text: &SharedString,
        file_ids: Option<Vec<String>>,
        uploads: &[SharedString],
        cx: &mut Context<Self>,
    ) {
        // A newer edit here: the main window's Undo for the post must not
        // put an older text back over it.
        crate::edit_undo::superseded(post, cx);
        if let Some(live) = &mut self.live {
            let file_ids = live.edit_files(file_ids, uploads);
            live.send(matty_sync::Command::EditPost {
                post_id: post.to_string(),
                message: text.to_string(),
                file_ids,
            });
        }
    }

    fn set_upload_status(
        &mut self,
        id: &str,
        status: AttachmentStatus,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &self.content {
            Content::Channel(view) => view.update(cx, |view, cx| {
                view.set_upload_status(id, status, window, cx)
            }),
            Content::Thread(pane) => pane.update(cx, |pane, cx| {
                pane.set_upload_status(id, status, window, cx)
            }),
        }
    }

    fn set_upload_queued(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        match &self.content {
            Content::Channel(view) => {
                view.update(cx, |view, cx| view.set_upload_queued(id, window, cx))
            }
            Content::Thread(pane) => {
                pane.update(cx, |pane, cx| pane.set_upload_queued(id, window, cx))
            }
        }
    }

    fn set_download(&mut self, file_id: SharedString, state: FileDownload, cx: &mut Context<Self>) {
        Downloads::set(cx, file_id, state);
        match &self.content {
            Content::Channel(view) => view.update(cx, |_, cx| cx.notify()),
            Content::Thread(pane) => pane.update(cx, |_, cx| cx.notify()),
        }
    }

    fn typing_ended(&mut self, (names, thread, _): TypingLeft, cx: &mut Context<Self>) {
        match &self.content {
            Content::Channel(view) => {
                if let Some(names) = names {
                    view.update(cx, |view, cx| view.set_typing(names, cx));
                }
            }
            Content::Thread(pane) => {
                if let Some(names) = thread {
                    pane.update(cx, |pane, cx| pane.set_typing(names, cx));
                }
            }
        }
    }

    fn also_reply_to(&mut self, _: &SharedString, reply: &Outgoing<'_>, cx: &mut Context<Self>) {
        // Without the files, which stay in the thread.
        if !reply.text.trim().is_empty() {
            self.send_post(
                &Outgoing {
                    channel: reply.channel.clone(),
                    root: SharedString::default(),
                    text: reply.text,
                    files: &[],
                    unfurl: reply.unfurl,
                    remind: None,
                    burn: false,
                    priority: None,
                },
                cx,
            );
        }
    }

    fn own_channel_event(
        &mut self,
        view: &Entity<ChannelView>,
        event: &ChannelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let channel = self.target.channel().clone();
        match event {
            // A split pane's threads open in the right pane, as the main
            // pane's do.
            ChannelEvent::OpenThread(root) if self.host == Host::Split => {
                cx.emit(PaneEvent::OpenThread(root.clone()));
            }
            ChannelEvent::OpenThread(root) | ChannelEvent::OpenThreadWindow(root) => {
                self.pop_out_thread(root.clone(), cx);
            }
            ChannelEvent::ReplyWith { root, text } if self.host == Host::Split => {
                cx.emit(PaneEvent::ReplyWith {
                    root: root.clone(),
                    text: text.clone(),
                });
            }
            ChannelEvent::ReplyWith { root, text } => {
                let target = Target::Thread {
                    root: root.clone(),
                    channel,
                };
                let (server, thread) = (self.server.clone(), target.clone());
                let (root, text) = (root.clone(), text.to_string());
                open_then(self.live.as_ref(), target, cx, move |cx| {
                    let shown = open_windows(cx)
                        .into_iter()
                        .find(|(_, on, open)| *on == server && *open == thread);
                    if let Some((window, ..)) = shown {
                        window
                            .update(cx, |pop_out, _, cx| {
                                if let Content::Thread(pane) = &pop_out.content {
                                    pane.update(cx, |pane, cx| pane.reply_with(root, text, cx));
                                }
                            })
                            .ok();
                    }
                });
            }
            ChannelEvent::SwapPanes => cx.emit(PaneEvent::Swap),
            ChannelEvent::ClosePane => cx.emit(PaneEvent::ClosePane),
            ChannelEvent::Post(PostEvent::Slash(request)) => self.slash(request, cx),
            ChannelEvent::Schedule {
                text,
                files,
                at,
                weeks,
                ..
            } if self.live.as_ref().is_some_and(Live::cannot_schedule) => {
                // Files can't wait on this computer.
                if !files.is_empty() {
                    view.update(cx, |view, cx| view.put_back(text, window, cx));
                    return self.say("kept-text", t!("notice-text-not-kept"), cx);
                }
                // Nowhere to keep them puts the text back, once.
                let weeks = if self.account_key(cx).is_some() {
                    *weeks
                } else {
                    1
                };
                for time in crate::scheduled::weekly(*at, weeks) {
                    self.keep_text(view, text, Keep::Until(time), window, cx);
                }
            }
            ChannelEvent::Schedule {
                text,
                files,
                at,
                priority,
                weeks,
            } => {
                if let Some(live) = &mut self.live {
                    // One a week (#1784); the files go with the first only.
                    for time in crate::scheduled::weekly(*at, *weeks).into_iter().rev() {
                        let files: &[SharedString] = if time == *at { files } else { &[] };
                        live.schedule(&channel, "", (text, files, time), priority.clone());
                    }
                }
            }
            ChannelEvent::MarkRead => {
                if let Target::Channel(id) = &self.target {
                    self.send(matty_sync::Command::ViewChannel {
                        channel_id: id.to_string(),
                        prev_channel_id: String::new(),
                    });
                }
                self.kept_unread = false;
            }
            ChannelEvent::ToggleFavorite(favorite) => self.send(matty_sync::Command::SetFavorite {
                channel_id: channel.to_string(),
                favorite: *favorite,
            }),
            ChannelEvent::Close => self.send(matty_sync::Command::CloseDirect {
                channel_id: channel.to_string(),
            }),
            ChannelEvent::SendHeldNow => {
                if let Some(live) = &self.live {
                    let here = |held: &crate::send_online::HeldMessage| held.channel_id == *channel;
                    for held in crate::send_online::take_held(here, cx) {
                        live.send(crate::send_online::send_command(&channel, &held.message));
                    }
                }
            }
            ChannelEvent::OpenPinned => self.ask(Ask::Pinned(channel), cx),
            ChannelEvent::OpenFiles => self.ask(Ask::Files(channel), cx),
            ChannelEvent::OpenInfo => self.ask(Ask::Info(channel), cx),
            ChannelEvent::Post(PostEvent::OpenDirect { user_id, .. }) => {
                self.ask(Ask::OpenDirect(user_id.clone()), cx)
            }
            ChannelEvent::OpenPermalink { channel, post } => self.ask(
                Ask::Show {
                    channel: channel.clone(),
                    post: Some(post.clone()),
                },
                cx,
            ),
            ChannelEvent::Post(PostEvent::Forward(post)) => self.ask(
                Ask::Forward {
                    channel,
                    post: post.clone(),
                },
                cx,
            ),
            ChannelEvent::ForwardMany(posts) => self.ask(
                Ask::ForwardMany {
                    channel,
                    posts: posts.clone(),
                },
                cx,
            ),
            // The rest is the main window's to do for this channel.
            _ => self.ask(
                Ask::Channel {
                    view: view.clone(),
                    event: Box::new(event.clone()),
                },
                cx,
            ),
        }
    }

    fn own_pane_event(
        &mut self,
        pane: &Entity<RightPaneView>,
        event: &RightPaneEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // A listing's own threads open and close in its window.
            RightPaneEvent::OpenThread(root) => {
                self.kept_unread = false;
                // Sync lets the listing go while its thread shows, as in
                // the main window, so a refresh can't replace the thread.
                if let Some(live) = self.live.as_mut() {
                    live.close_listing();
                    live.open_thread(root);
                }
            }
            RightPaneEvent::Back => {
                if let Some(live) = self.live.as_mut() {
                    live.close_thread();
                }
                // The pane shows its copy of the listing; sync loads it
                // fresh. A search stays as it was.
                if !matches!(self.target, Target::Search(_)) {
                    self.opened = false;
                    self.open_with_sync(window, cx);
                }
            }
            RightPaneEvent::Schedule { text, .. }
                if self.live.as_ref().is_some_and(Live::cannot_schedule) =>
            {
                pane.update(cx, |pane, cx| pane.append_to_reply(text, window, cx));
                self.say("kept-text", t!("notice-text-not-kept"), cx);
            }
            RightPaneEvent::Schedule {
                channel,
                root,
                text,
                files,
                at,
            } => {
                if let Some(live) = &mut self.live {
                    live.schedule(channel, root, (text, files, *at), None);
                }
            }
            RightPaneEvent::Search(query) => self.search(pane, query, window, cx),
            RightPaneEvent::SearchMine => {
                let query = self
                    .live
                    .as_ref()
                    .and_then(|live| crate::main_window::mine_query(live, None));
                if let Some(query) = query {
                    self.search(pane, &query.into(), window, cx);
                }
            }
            RightPaneEvent::SearchScope { all, query } => {
                if let Some(live) = self.live.as_mut() {
                    live.set_search_all_teams(*all);
                }
                self.search(pane, query, window, cx);
            }
            RightPaneEvent::SearchMore => {
                if let Some(model) = self.live.as_mut().and_then(Live::search_more) {
                    pane.update(cx, |pane, cx| pane.set_search(model, window, cx));
                }
            }
            RightPaneEvent::Close => self.close(window, cx),
            RightPaneEvent::Post(PostEvent::Slash(request)) => self.slash(request, cx),
            RightPaneEvent::SetSaved { post, saved } => {
                if let Some(live) = &mut self.live {
                    live.set_saved(post, *saved);
                }
            }
            RightPaneEvent::SetPinned { post, pinned } => {
                if let Some(live) = &mut self.live {
                    live.set_pinned(post, *pinned);
                }
            }
            // On a thread it goes into the reply; a listing has no composer.
            RightPaneEvent::Mention(username)
                if matches!(pane.read(cx).content(), Some(RightPaneContent::Thread(_))) =>
            {
                let text = format!("@{username}");
                pane.update(cx, |pane, cx| pane.append_to_reply(&text, window, cx));
            }
            RightPaneEvent::Post(PostEvent::OpenDirect { user_id, .. }) => {
                self.ask(Ask::OpenDirect(user_id.clone()), cx)
            }
            RightPaneEvent::Post(PostEvent::Forward(post)) => {
                let channel = self.live.as_ref().and_then(|live| live.post_channel(post));
                let channel = channel.map_or_else(|| self.target.channel().clone(), Into::into);
                let post = post.clone();
                self.ask(Ask::Forward { channel, post }, cx)
            }
            RightPaneEvent::Jump { channel, post } => self.ask(
                Ask::Show {
                    channel: channel.clone(),
                    post: Some(post.clone()),
                },
                cx,
            ),
            RightPaneEvent::Post(PostEvent::ReplyPrivately { .. })
            | RightPaneEvent::Post(PostEvent::ViewProfile(_))
            | RightPaneEvent::SearchDay { .. }
            | RightPaneEvent::Post(PostEvent::MoveThread(_))
            | RightPaneEvent::Post(PostEvent::MoveMine(_))
            | RightPaneEvent::Post(PostEvent::Burn(_))
            | RightPaneEvent::ContinueInChannel { .. }
            | RightPaneEvent::SaveMentionList { .. }
            | RightPaneEvent::Mention(_)
            | RightPaneEvent::Post(PostEvent::OpenScheduled)
            | RightPaneEvent::Post(PostEvent::OpenEditHistory(_))
            | RightPaneEvent::Post(PostEvent::AddToChannel(_))
            | RightPaneEvent::Post(PostEvent::Flag(_))
            | RightPaneEvent::SaveResults(_) => self.ask(
                Ask::Pane {
                    pane: pane.clone(),
                    event: Box::new(event.clone()),
                },
                cx,
            ),
            // The pane is in a window of its own already: nothing to expand
            // over, and it opens no second one.
            RightPaneEvent::ToggleExpand
            | RightPaneEvent::PopOut(_)
            | RightPaneEvent::PopOutListing(_) => {}
            // Channel info and the edit history open in the main window's
            // right pane, never here, so what they ask never comes.
            _ => unanswered(),
        }
    }
}
