//! What the app can ask for. None of these wait for the server: each one
//! returns at once, and what changed arrives as a [`CoreEvent`].

use std::collections::HashMap;

use flutter_rust_bridge::frb;
use matty_api::models::{ScheduledMetadata, ScheduledPost};
use matty_model::bookmarks::MAX_BOOKMARK_NAME;
use matty_model::messages::BURN_ON_READ;
use matty_model::previews::is_web_page;
use matty_sync::{BookmarkCommand, Command, ImageSize, Listing, Request};

use super::rows::{
    AdminNote, BannerSettings, BookmarkProblem, ChannelRow, CoreEvent, EmojiChoice, FlagForm,
    ForwardPlace, LinkStep, Moves, NotifyChange, PersonRow, SendPriority,
};
use crate::demo;
use crate::frb_generated::{FLUTTER_RUST_BRIDGE_HANDLER, StreamSink};
use crate::session::{self, session};

/// Runs once, when Dart calls `RustLib.init()`.
#[frb(init)]
pub fn init_app() {
    flutter_rust_bridge::setup_default_user_utils();
    // The bridge would run what Dart calls on as many threads as there are
    // cores, and on a busy phone the last tap could then count as the first.
    // One thread keeps the order. What takes long is `async` instead.
    let mut threads = FLUTTER_RUST_BRIDGE_HANDLER.thread_pool().0.clone();
    threads.set_num_threads(1);
}

/// Gets the made-up demo workspace from the internet, into the app's `cache`
/// folder, before `open_demo`. With `latest` also when it is there already.
/// Answers what went wrong, in a sentence, or null.
pub async fn fetch_demo(cache: String, latest: bool) -> Option<String> {
    demo::fetch(&cache, latest).await.err()
}

/// Opens the demo workspace `fetch_demo` got, which needs no server. The stream it
/// returns to Dart is where every change arrives. Opening again replaces the
/// workspace that was open, so a hot restart starts over. `opening` is from
/// `next_opening`.
pub fn open_demo(events: StreamSink<CoreEvent>, opening: u32, cache: String) -> Result<(), String> {
    session::open_demo(opening, &cache, move |event| events.add(event).is_ok())
}

/// Tells the others in a channel, or in the thread `root_id`, that the user is
/// typing. It can be called with every letter: Rust sends what the server
/// allows.
pub fn typing(channel_id: String, root_id: String) {
    session::send(Command::Typing {
        channel_id,
        parent_id: root_id,
    });
}

/// Mutes a channel, or ends that. Muted, it is only unread when someone
/// mentions the user. `until`, in milliseconds since 1970, is when it ends by
/// itself.
pub fn mute_channel(channel_id: String, mute: bool, until: Option<i64>) {
    session().mute_channel(&channel_id, mute, until);
}

/// Takes a direct or group message off the user's list, until someone writes in
/// it or the user opens it again.
pub fn close_conversation(channel_id: String) {
    session::send(Command::CloseDirect { channel_id });
}

/// Whether the user hid someone's messages.
#[frb(sync)]
pub fn hides_person(user_id: String) -> bool {
    session().hides_person(&user_id)
}

/// Hides someone's messages wherever the user has Matty, or shows them again.
pub fn hide_person(user_id: String, hidden: bool) {
    session().hide_person(&user_id, hidden);
}

/// Shows one hidden message, until the app closes.
pub fn show_hidden(post_id: String) {
    session().show_hidden(post_id);
}

/// Changes what a channel notifies the user's phones about.
pub fn change_channel_notify(channel_id: String, change: NotifyChange) {
    session().change_channel_notify(channel_id, change);
}

/// Puts a channel in the user's Favorites, or takes it out.
pub fn favorite_channel(channel_id: String, favorite: bool) {
    session::send(Command::SetFavorite {
        channel_id,
        favorite,
    });
}

/// Shows another team's channels.
pub fn show_team(team_id: String) {
    session().show_team(team_id);
}

/// Closes what the server's admin tells everyone, until that says something
/// else.
pub fn close_announcement() {
    session().close_announcement();
}

/// Starts sending a channel's messages, and marks it read.
pub fn open_channel(channel_id: String) {
    session().open_channel(channel_id);
}

/// Starts sending what `ChannelAbout` says of a channel that no conversation
/// shows, for its details. Marks nothing read. `close_channel` stops it.
pub fn watch_channel(channel_id: String) {
    session().watch_channel(channel_id);
}

/// Fetches the last message of a conversation whose `ChannelRow::preview` is
/// empty although it has messages.
pub fn load_preview(channel_id: String) {
    session().load_preview(channel_id);
}

/// Stops sending a channel's messages.
pub fn close_channel(channel_id: String) {
    if let Some(session) = session::current() {
        session.close_channel(channel_id);
    }
}

/// Loads messages from before the oldest one of an open channel.
pub fn load_older(channel_id: String) {
    session().load_older(channel_id);
}

/// Loads replies from before the oldest one of an open thread.
pub fn load_older_replies(root_id: String) {
    session::send(Command::LoadOlderReplies { root_id });
}

/// Loads messages from after the newest one shown, when there are any.
pub fn load_newer(channel_id: String) {
    session::send(Command::LoadNewer { channel_id });
}

/// Makes an open channel's messages those around one of them. When that cannot
/// be, `CoreEvent::NotShown` says so.
pub fn show_message(channel_id: String, post_id: String) {
    session::send(Command::LoadAround {
        channel_id,
        post_id,
    });
}

/// Makes an open channel's messages its newest ones again.
pub fn show_newest(channel_id: String) {
    session::send(Command::LoadLatest { channel_id });
}

/// Searches the open team's messages and the user's direct ones, or those of
/// `all_teams`. The answer is `CoreEvent::Found`. `utc_offset` is the phone's,
/// in seconds, for terms such as `on:2026-12-24`.
pub fn search(terms: String, utc_offset: i32, all_teams: bool) {
    session().search(terms, utc_offset, all_teams);
}

/// Asks for the next page of what `search` found, also after that failed.
pub fn search_more() {
    session().search_more();
}

/// Loads the messages the user saved, which arrive as `CoreEvent::Saved`.
pub fn load_saved() {
    if let Some(session) = session::current() {
        session.load_listing(Listing::Saved);
    }
}

/// Loads the open team's channels, which arrive as `CoreEvent::Directory`.
pub fn browse_channels() {
    session().browse_channels();
}

/// Joins a channel. `CoreEvent::Opened` says when it can be opened.
pub fn join_channel(channel_id: String) {
    session::send(Request::JoinChannel { channel_id });
}

/// Creates a channel in the open team with the user in it.
/// `CoreEvent::Opened` says when it can be opened. False when the open account
/// is not the one with the key `account`.
#[frb(sync)]
pub fn create_channel(account: String, name: String, purpose: String, private: bool) -> bool {
    session::act_on(&account, |session| {
        session.create_channel(&name, &purpose, private);
    })
}

/// Changes a channel's name, what it is for and its header. Its address stays.
/// False when the open account is not the one with the key `account`.
#[frb(sync)]
pub fn change_channel(
    account: String,
    channel_id: String,
    name: String,
    purpose: String,
    header: String,
) -> bool {
    session::act_on(&account, |session| {
        session.send(Request::PatchChannel {
            channel_id,
            patch: matty_api::ChannelPatch {
                display_name: Some(name.trim().to_owned()),
                purpose: Some(purpose.trim().to_owned()),
                header: Some(header.trim().to_owned()),
                ..Default::default()
            },
        });
    })
}

/// Changes the banner at a channel's top. False when the open account is not
/// the one with the key `account`.
#[frb(sync)]
pub fn change_banner(account: String, channel_id: String, banner: BannerSettings) -> bool {
    session::act_on(&account, |session| {
        session.send(Request::PatchChannel {
            channel_id,
            patch: matty_api::ChannelPatch {
                banner_info: Some(matty_api::models::ChannelBanner {
                    enabled: banner.enabled,
                    text: banner.text.trim().to_owned(),
                    background_color: format!("#{:06x}", banner.color),
                }),
                ..Default::default()
            },
        });
    })
}

/// How a banner would look.
#[frb(sync)]
pub fn banner_preview(text: String, color: u32) -> Option<AdminNote> {
    session::channel_banner((&text, &format!("#{color:06x}")))
}

/// Marks a followed thread read.
pub fn read_thread(root_id: String) {
    session().read_thread(root_id);
}

/// Marks every thread the user follows in the open team read.
pub fn read_all_threads() {
    session().read_all_threads();
}

/// Counts a followed thread's newest reply as unread again.
pub fn unread_thread(root_id: String) {
    session().unread_thread(root_id);
}

/// Finds a channel's first message on the first of `days` that has any, which
/// arrives as `CoreEvent::DateFound`. Each day is such as `2026-12-25`, with
/// its start in milliseconds since 1970; with none it is the channel's first
/// message. `offset` is how far the user's time zone is from UTC, in seconds.
pub fn jump_to_date(channel_id: String, days: Vec<(String, i64)>, offset: i32) {
    session().jump_to_date(channel_id, days, offset);
}

/// Makes a link to a file that works without signing in, which arrives as
/// `CoreEvent::PublicLink`.
pub fn make_public_link(file_id: String) {
    session::send(Request::FileLink { file_id });
}

/// Accepts the server's terms of service, or declines them.
pub fn answer_terms(terms_id: String, accepted: bool) {
    session::send(Request::AnswerTerms { terms_id, accepted });
}

/// Archives a channel: nobody can write in it any more, and it leaves
/// everyone's list.
pub fn archive_channel(channel_id: String) {
    session::send(Request::ArchiveChannel { channel_id });
}

/// Brings an archived channel back for everyone who was in it.
pub fn unarchive_channel(channel_id: String) {
    session::send(Request::UnarchiveChannel { channel_id });
}

/// Makes a public channel private, or a private one public.
pub fn convert_channel(channel_id: String, private: bool) {
    session::send(Request::SetChannelPrivacy {
        channel_id,
        private,
    });
}

/// Asks which teams everyone in a group message is in, which arrives as
/// `CoreEvent::CommonTeams`.
pub fn find_common_teams(channel_id: String) {
    session::send(Request::CommonTeams { channel_id });
}

/// Turns a group message into a private channel of one of those teams. False
/// when the open account is not the one with the key `account`.
#[frb(sync)]
pub fn convert_group(account: String, channel_id: String, team_id: String, name: String) -> bool {
    session::act_on(&account, |session| {
        session.convert_group(channel_id, team_id, &name);
    })
}

/// Takes a message, or its thread, to another channel.
pub fn move_message(post_id: String, channel_id: String, what: Moves) {
    session().move_message(post_id, channel_id, what);
}

/// Marks `words` in one channel's messages, on this phone. Each may hold
/// several, separated by commas. Answers with the words it marks from now on,
/// for `open_account`.
#[frb(sync)]
pub fn set_channel_words(channel_id: String, words: Vec<String>) -> Vec<String> {
    session().set_channel_words(channel_id, &words)
}

/// Loads a channel's pinned messages, which arrive as `CoreEvent::Pinned`.
pub fn load_pinned(channel_id: String) {
    session::send(Command::LoadListing(Listing::Pinned { channel_id }));
}

/// What is wrong with a bookmark as written. `link` is null for a file.
#[frb(sync)]
pub fn bookmark_problem(name: String, link: Option<String>) -> Option<BookmarkProblem> {
    let name = name.trim();
    match link {
        Some(link) if matty_model::bookmarks::bookmark_link(&link).is_none() => {
            Some(BookmarkProblem::Link)
        }
        None if name.is_empty() => Some(BookmarkProblem::NoName),
        _ if name.chars().count() > MAX_BOOKMARK_NAME => Some(BookmarkProblem::LongName),
        _ => None,
    }
}

/// Adds a link to a channel's bookmarks, or changes the bookmark
/// `bookmark_id`. `link` is empty for a file's, and `emoji` is a name. False
/// when the open account is not the one with the key `account`.
#[frb(sync)]
pub fn save_bookmark(
    account: String,
    channel_id: String,
    bookmark_id: Option<String>,
    name: String,
    link: String,
    emoji: String,
) -> bool {
    let link_url = matty_model::bookmarks::bookmark_link(&link).unwrap_or_default();
    let display_name = match name.trim() {
        // As the web app names it.
        "" => url::Url::parse(&link_url)
            .ok()
            .and_then(|url| url.host_str().map(str::to_owned))
            .unwrap_or_default(),
        name => name.to_owned(),
    };
    let command = Command::Bookmark(match bookmark_id {
        Some(bookmark_id) => BookmarkCommand::Edit {
            channel_id,
            bookmark_id,
            display_name,
            link_url,
            emoji,
        },
        None => BookmarkCommand::AddLink {
            channel_id,
            display_name,
            link_url,
            emoji,
        },
    });
    session::act_on(&account, |session| session.send(command))
}

/// Uploads the file at `path` and adds it to a channel's bookmarks. False when
/// the phone cannot read it, or when the open account is not the one with the
/// key `account`.
pub fn add_bookmark_file(
    account: String,
    channel_id: String,
    path: String,
    file_name: String,
    name: String,
    emoji: String,
) -> bool {
    // Another account can open while a large file is read.
    let Some(session) = session::session_of(&account) else {
        return false;
    };
    let Ok(bytes) = std::fs::read(path) else {
        return false;
    };
    session.send(Command::Bookmark(BookmarkCommand::AddFile {
        channel_id,
        display_name: name.trim().to_owned(),
        emoji,
        file_name,
        bytes: bytes.into(),
    }));
    true
}

/// Takes a bookmark off a channel, for everyone.
pub fn delete_bookmark(channel_id: String, bookmark_id: String) {
    session::send(Command::Bookmark(BookmarkCommand::Delete {
        channel_id,
        bookmark_id,
    }));
}

/// Moves a bookmark to `index`, counted without it.
pub fn move_bookmark(channel_id: String, bookmark_id: String, index: u32) {
    session::send(Command::Bookmark(BookmarkCommand::Move {
        channel_id,
        bookmark_id,
        index: index as usize,
    }));
}

/// Loads a channel's newest files, which arrive as `CoreEvent::Files`.
pub fn load_files(channel_id: String) {
    session().load_files(channel_id);
}

/// Leaves a channel.
pub fn leave_channel(channel_id: String) {
    session::send(Request::LeaveChannel { channel_id });
}

/// Loads who is in a channel, which arrives as `CoreEvent::Members`.
pub fn load_members(channel_id: String) {
    session().load_members(channel_id);
}

/// Loads older mentions of the user. `CoreEvent::Activity` brings them.
pub fn load_older_mentions() {
    session().load_older_mentions();
}

/// Loads older threads the user follows. `CoreEvent::Activity` brings them.
pub fn load_older_threads() {
    session().load_older_threads();
}

/// Loads who can be added to a channel, which arrives as `CoreEvent::Addable`.
pub fn find_addable(channel_id: String) {
    session().find_addable(channel_id);
}

/// Adds the people to the channel that `PostRow::to_add` of a message names.
#[frb(sync)]
pub fn add_mentioned(post_id: String) {
    session().add_mentioned(&post_id);
}

/// Adds people to a channel. Its members are sent again after that.
pub fn add_members(channel_id: String, user_ids: Vec<String>) {
    session().add_members(channel_id, user_ids);
}

/// Removes someone from a channel. Its members are sent again after that.
pub fn remove_member(channel_id: String, user_id: String) {
    session().remove_member(channel_id, user_id);
}

/// Makes someone an admin of a channel, or no longer one. Its members are sent
/// again after that.
pub fn set_channel_admin(channel_id: String, user_id: String, admin: bool) {
    session::send(Request::SetChannelAdmin {
        channel_id,
        user_id,
        admin,
    });
}

/// Says which conversation the user looks at, so that what arrives there is
/// read: a channel, or the thread that `root_id` starts in it. Both are empty
/// when there is none, or the app is not on screen.
#[frb(sync)]
pub fn look_at(channel_id: String, root_id: String) {
    if let Some(session) = session::current() {
        session.look_at((!channel_id.is_empty()).then_some((channel_id, root_id)));
    }
}

/// Starts sending a thread's messages.
pub fn open_thread(root_id: String) {
    session().open_thread(root_id);
}

/// Stops sending a thread's messages.
pub fn close_thread(root_id: String) {
    if let Some(session) = session::current() {
        session.close_thread(root_id);
    }
}

/// Sends a message, written in Markdown. `root_id` is the thread it replies
/// to, or empty. `file_ids` are what `upload` answered with. With `burn` it is
/// deleted some time after it is read; a server that does not do that refuses
/// it, so it never goes as one that stays. False when the open account is not
/// the one with the key `account`.
#[frb(sync)]
pub fn send_message(
    account: String,
    channel_id: String,
    root_id: String,
    message: String,
    file_ids: Vec<String>,
    priority: Option<SendPriority>,
    burn: bool,
) -> bool {
    let priority = session::priority(priority, &root_id).map(Box::new);
    session::act_on(&account, |session| {
        session.send(Command::SendPost {
            pending_post_id: String::new(),
            channel_id,
            root_id,
            message,
            file_ids,
            local_files: Vec::new(),
            props: HashMap::new(),
            priority,
            kind: if burn {
                BURN_ON_READ.to_owned()
            } else {
                String::new()
            },
        });
    })
}

/// Has the server send a message at a time in milliseconds since 1970.
/// `CoreEvent::Scheduled` lists it then, or `CoreEvent::NotScheduled` says why
/// not. False when the open account is not the one with the key `account`.
#[frb(sync)]
pub fn schedule_message(
    account: String,
    channel_id: String,
    root_id: String,
    message: String,
    file_ids: Vec<String>,
    at: i64,
    priority: Option<SendPriority>,
) -> bool {
    let priority = session::priority(priority, &root_id);
    session::act_on(&account, |session| {
        session.send(Command::Schedule(Box::new(ScheduledPost {
            channel_id,
            root_id,
            message,
            file_ids,
            scheduled_at: at,
            metadata: ScheduledMetadata { priority },
            ..ScheduledPost::default()
        })));
    })
}

/// Changes a scheduled message's text and time. False as for
/// [`schedule_message`].
#[frb(sync)]
pub fn change_scheduled(account: String, id: String, message: String, at: i64) -> bool {
    session::act_on(&account, |session| {
        session.change_scheduled(&id, message, at);
    })
}

/// Sends a scheduled message now instead. False as for [`schedule_message`].
#[frb(sync)]
pub fn send_scheduled_now(account: String, id: String) -> bool {
    session::act_on(&account, |session| {
        session.send(Command::SendScheduledNow { id });
    })
}

/// Deletes a scheduled message, so that it is never sent. False as for
/// [`schedule_message`].
#[frb(sync)]
pub fn delete_scheduled(account: String, id: String) -> bool {
    session::act_on(&account, |session| {
        session.send(Command::DeleteScheduled { id });
    })
}

/// What reporting a message in the open team asks, or null when the server
/// takes no reports there.
#[frb(sync)]
pub fn flag_form() -> Option<FlagForm> {
    session().flag_form()
}

/// Reports a message to the team's content reviewers, for one of the reasons
/// of [`flag_form`]. False when the open account is not the one with the key
/// `account`.
#[frb(sync)]
pub fn flag_message(account: String, post_id: String, reason: String, comment: String) -> bool {
    session::act_on(&account, |session| {
        session.send(Request::FlagPost {
            post_id,
            reason,
            comment: comment.trim().to_owned(),
        });
    })
}

/// Where a message can be forwarded to.
#[frb(sync)]
pub fn forward_place(post_id: String) -> ForwardPlace {
    session().forward_place(&post_id)
}

/// Sends a message to a channel as a quote, under a comment, which can be
/// empty. False when the open account is not the one with the key `account`.
#[frb(sync)]
pub fn forward_message(
    account: String,
    post_id: String,
    channel_id: String,
    comment: String,
) -> bool {
    let Some(session) = session::session_of(&account) else {
        return false;
    };
    let message = matty_model::forward::message(&comment, &session.link_to(&post_id));
    send_message(
        account,
        channel_id,
        String::new(),
        message,
        Vec::new(),
        None,
        false,
    )
}

/// Changes a message's text and takes the files with the ids `removed` off it.
/// The row changes once the server has it. False when the open account is not
/// the one with the key `account`.
#[frb(sync)]
pub fn edit_message(
    account: String,
    post_id: String,
    message: String,
    removed: Vec<String>,
) -> bool {
    session::act_on(&account, |session| {
        session.edit_message(post_id, message, &removed);
    })
}

/// Loads what one of the user's messages said before it was edited, which
/// arrives as `CoreEvent::Versions`. `edit_message` brings one back.
pub fn load_versions(post_id: String) {
    session::send(Command::LoadListing(Listing::EditHistory { post_id }));
}

/// Deletes a message and its replies, or drops one that was not sent.
pub fn delete_message(post_id: String) {
    session::send(Command::DeletePost { post_id });
}

/// Sends a message that failed again.
pub fn retry_message(post_id: String) {
    session::send(Command::Retry {
        pending_post_id: post_id,
    });
}

/// Adds the user's reaction to a message, or takes it back. `name` is the
/// emoji's Mattermost name, such as `heart`.
pub fn toggle_reaction(post_id: String, name: String) {
    session::send(Command::ToggleReaction {
        post_id,
        emoji_name: name,
    });
}

/// Saves a message for later, or takes it off the saved ones.
pub fn set_saved(post_id: String, saved: bool) {
    session::send(Command::SetSaved { post_id, saved });
}

/// Pins a message to its channel, or takes it off.
pub fn set_pinned(post_id: String, pinned: bool) {
    session::send(Request::SetPinned { post_id, pinned });
}

/// Takes the preview of a link off the user's own message, for everyone.
pub fn remove_link_preview(post_id: String) {
    session::send(Request::RemoveLinkPreview { post_id });
}

/// Marks a channel, or a reply's thread, unread from this message on.
pub fn mark_unread(post_id: String) {
    session().mark_unread(post_id);
}

/// Has the server's own bot send the user a message about this one, at a time
/// in seconds since 1970.
pub fn remind_me(post_id: String, at: i64) {
    session::send(Request::SetReminder {
        post_id,
        target_time: at,
    });
}

/// Follows a thread, or stops following it.
pub fn follow_thread(root_id: String, follow: bool) {
    session().follow_thread(root_id, follow);
}

/// Keeps what the user has written so far, with the ids of the files that go
/// with it. Without either there is no draft. False when the open account is
/// not the one with the key `account`.
#[frb(sync)]
pub fn save_draft(
    account: String,
    channel_id: String,
    root_id: String,
    text: String,
    file_ids: Vec<String>,
) -> bool {
    session::act_on(&account, |session| {
        session.send(Command::SaveDraft {
            channel_id,
            root_id,
            message: text,
            file_ids,
        });
    })
}

/// Asks for everyone the user can write to, who arrive as
/// `CoreEvent::People`.
pub fn load_people() {
    session().load_people();
}

/// Has `CoreEvent::People` come again with those that `term` names, on a server
/// with more people than it lists.
pub fn find_people(term: String) {
    session().find_people(term);
}

/// The user's direct message with someone. When there is none yet, it is
/// made, and arrives as `CoreEvent::Opened`.
#[frb(sync)]
pub fn message_person(user_id: String) -> Option<ChannelRow> {
    session().message_person(user_id)
}

/// Opens the group message with these people, up to seven, and makes it when
/// there is none. It arrives as `CoreEvent::Opened`.
pub fn message_group(user_ids: Vec<String>) {
    session::send(Request::OpenDirect { user_ids });
}

/// Asks the server for what the phone may have missed.
pub fn catch_up() {
    session::send(Command::Resync);
}

/// Acknowledges a message that asks for it, or takes that back.
pub fn acknowledge(post_id: String, acknowledged: bool) {
    session::send(Command::Acknowledge {
        post_id,
        acknowledged,
    });
}

/// The people with these ids, in the same order, but for those the phone does
/// not know yet.
#[frb(sync)]
pub fn people(user_ids: Vec<String>) -> Vec<PersonRow> {
    session().people(&user_ids)
}

/// The web address of a message.
#[frb(sync)]
pub fn link_to(post_id: String) -> String {
    session().link_to(&post_id)
}

/// The web address of a channel.
#[frb(sync)]
pub fn link_to_channel(channel_id: String) -> String {
    session().link_to_channel(&channel_id)
}

/// Every emoji, the server's own first.
#[frb(sync)]
pub fn emoji_choices() -> Vec<EmojiChoice> {
    session().emoji_choices()
}

/// What to do with a link someone tapped, which can be a `Span`'s.
#[frb(sync)]
pub fn follow_link(url: String) -> LinkStep {
    session().follow_link(url)
}

/// Looks for GIFs, or for the popular ones without a `query`, from `offset` on.
/// They arrive as `CoreEvent::Gifs`.
pub fn search_gifs(query: String, offset: u32) {
    session::send(Command::SearchGifs {
        query,
        offset,
        lang: "en".to_owned(),
    });
}

/// Loads someone's picture, which arrives as `CoreEvent::Avatar`. A list of
/// people asks as its rows come on screen, not for all of a server at once.
pub fn need_avatar(user_id: String) {
    if let Some(session) = session::current() {
        session.need_avatar(&user_id);
    }
}

/// Loads an attached image or one on the web, which arrives as
/// `CoreEvent::Image`.
pub fn load_image(file_id: String, animated: bool) {
    if is_web_page(&file_id) {
        session::send(Command::LoadRemoteImage { url: file_id });
        return;
    }
    session::send(Command::LoadImage {
        file_id,
        size: if animated {
            ImageSize::Original
        } else {
            ImageSize::Preview
        },
    });
}

/// Loads the picture of an integration, which also arrives as
/// `CoreEvent::Image`. Whoever posts chooses its address, so it does not come
/// from the phone's own network.
pub fn load_icon(url: String) {
    session::send(Command::LoadPublicImage { url });
}

/// Uploads the file at `path` for a message in a channel. How it goes arrives
/// as `CoreEvent::Upload` with this `id`, which the app makes up. False when
/// the phone cannot read it, or when the open account is not the one with the
/// key `account`. `width` and `height` are a picture's, and 0 for anything
/// else.
pub fn upload(
    account: String,
    id: String,
    channel_id: String,
    path: String,
    name: String,
    width: i32,
    height: i32,
) -> bool {
    let Some(session) = session::session_of(&account) else {
        return false;
    };
    let path = std::path::PathBuf::from(path);
    let Ok(about) = std::fs::File::open(&path).and_then(|file| file.metadata()) else {
        return false;
    };
    session.upload(id, channel_id, name, path, about.len(), (width, height));
    true
}

/// Stops an upload.
pub fn cancel_upload(id: String) {
    session::send(Command::CancelUpload { upload_id: id });
}

/// Fetches an attached file, to open in another app. How it goes arrives as
/// `CoreEvent::Download`. The phone keeps it until Matty starts again.
pub fn download(file_id: String, name: String) {
    session().download(file_id, name);
}
