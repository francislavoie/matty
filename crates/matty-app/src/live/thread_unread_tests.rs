//! What is unread in a followed thread, where it shows outside the Threads
//! list: the footer under its root, and the "New messages" line inside.

use std::sync::Arc;

use matty_sync::{ChangeSet, Command, ThreadSummary};

use super::ChannelUpdate;
use super::Live;
use super::tests::{live, team};
use crate::sidebar::{ChannelKind, ChannelRow};

/// A window on team t1 with collapsed reply threads.
fn on_team() -> Live {
    let mut live = live();
    live.threads_on = Some(true);
    live.apply(&ChangeSet::Unreads {
        teams: Arc::from(vec![team("t1")]),
    });
    live
}

fn post(id: &str, user: &str, at: i64, root: &str) -> matty_api::models::Post {
    matty_api::models::Post {
        id: id.into(),
        channel_id: "c1".into(),
        user_id: user.into(),
        message: id.into(),
        create_at: at,
        root_id: root.into(),
        ..Default::default()
    }
}

/// The followed threads `(id, last_viewed_at, unread, mentions)`.
fn list(threads: &[(&str, i64, i64, i64)]) -> ChangeSet {
    ChangeSet::ThreadList {
        team_id: "t1".into(),
        threads: threads
            .iter()
            .map(|(id, viewed, unread, mentions)| ThreadSummary {
                id: (*id).into(),
                channel_id: "c1".into(),
                reply_count: 16,
                last_reply_at: 90,
                last_viewed_at: *viewed,
                unread_replies: *unread,
                unread_mentions: *mentions,
                participants: vec!["ada".into()],
            })
            .collect(),
        roots: threads
            .iter()
            .map(|(id, ..)| post(id, "ada", 1, ""))
            .collect(),
        more: false,
        failed: false,
    }
}

/// The thread "root" with replies `(id, user, at)`.
fn thread(replies: &[(&str, &str, i64)]) -> ChangeSet {
    let mut posts = vec![post("root", "ada", 1, "")];
    posts.extend(
        replies
            .iter()
            .map(|(id, user, at)| post(id, user, *at, "root")),
    );
    ChangeSet::Thread {
        root_id: "root".into(),
        posts: Arc::from(posts),
        older: false,
        failed: false,
    }
}

/// The reply under the "New messages" line.
fn line(model: Option<crate::right_pane::ThreadModel>) -> Option<String> {
    model.expect("the thread shows").new_from.map(Into::into)
}

fn reads(live: &Live) -> usize {
    live.sent
        .borrow()
        .iter()
        .filter(|command| matches!(command, Command::ReadThread { .. }))
        .count()
}

const SEEN: [(&str, &str, i64); 2] = [("r1", "ada", 10), ("r2", "ada", 20)];

/// Replies that come while nobody sees the open thread get the line once,
/// and it stays while they are read and more come.
#[test]
fn replies_that_come_while_away_get_the_new_messages_line() {
    let mut live = on_team();
    live.apply(&list(&[("root", 25, 0, 0)]));
    live.open_thread("root");
    assert_eq!(line(live.apply(&thread(&SEEN)).thread), None);

    let mut replies = SEEN.to_vec();
    // The user's own reply never starts the new ones.
    replies.extend([("mine", "me", 30), ("r3", "ada", 40)]);
    assert_eq!(line(live.apply(&thread(&replies)).thread), None);
    let away = live.apply_seeing(&list(&[("root", 25, 1, 0)]), None);
    assert_eq!(line(away.thread).as_deref(), Some("r3"));
    assert_eq!(away.threads.unwrap().unread(), 1);
    assert_eq!(reads(&live), 0);

    // More of them: the line keeps its place.
    replies.push(("r4", "ada", 50));
    live.apply(&thread(&replies));
    let more = live.apply_seeing(&list(&[("root", 25, 2, 0)]), None);
    assert_eq!(more.thread, None, "nothing moved");

    // Back at the window: read, with the line where it was.
    let back = live.see_thread("root");
    assert_eq!(back.threads.unwrap().unread(), 0);
    assert_eq!(reads(&live), 1);
    live.apply_seeing(&list(&[("root", 60, 0, 0)]), Some("root"));
    replies.push(("r5", "ada", 70));
    assert_eq!(
        line(live.apply(&thread(&replies)).thread).as_deref(),
        Some("r3")
    );
    let seen = live.apply_seeing(&list(&[("root", 60, 1, 0)]), Some("root"));
    assert_eq!(seen.thread, None, "read as it came, under the old line");
    assert_eq!(seen.threads.unwrap().unread(), 0);
    assert_eq!(reads(&live), 2);

    // Away again: the line moves down to what is new now.
    replies.push(("r6", "ada", 90));
    live.apply(&thread(&replies));
    let away = live.apply_seeing(&list(&[("root", 80, 1, 0)]), None);
    assert_eq!(line(away.thread).as_deref(), Some("r6"));
}

/// A reply the user watches arrive needs no line.
#[test]
fn a_reply_that_comes_on_screen_gets_no_line() {
    let mut live = on_team();
    live.apply(&list(&[("root", 25, 0, 0)]));
    live.open_thread("root");
    let mut replies = SEEN.to_vec();
    replies.push(("r3", "ada", 40));
    live.apply(&thread(&replies));
    let seen = live.apply_seeing(&list(&[("root", 25, 1, 0)]), Some("root"));
    assert_eq!(seen.thread, None);
    assert_eq!(line(live.apply(&thread(&replies)).thread), None);
}

/// Opened before the followed threads came, as from a notification at
/// launch: the line comes with them, though the user already sees it.
#[test]
fn the_line_comes_with_a_list_that_comes_late() {
    let mut live = on_team();
    live.open_thread("root");
    assert_eq!(line(live.apply(&thread(&SEEN)).thread), None);
    let listed = live.apply_seeing(&list(&[("root", 15, 1, 0)]), Some("root"));
    assert_eq!(line(listed.thread).as_deref(), Some("r2"));
    assert_eq!(reads(&live), 1);
}

/// Left and opened again, a read thread has no line; one with new replies
/// has it above those.
#[test]
fn the_line_goes_when_the_thread_is_left() {
    let mut live = on_team();
    live.apply(&list(&[("root", 15, 1, 0)]));
    live.open_thread("root");
    assert_eq!(
        line(live.apply(&thread(&SEEN)).thread).as_deref(),
        Some("r2")
    );
    live.see_thread("root");
    live.close_thread();
    assert_eq!(line(live.open_thread("root")), None);
    assert_eq!(line(live.reopen_thread()), None);
    live.apply(&list(&[("root", 5, 2, 0)]));
    assert_eq!(line(live.reopen_thread()).as_deref(), Some("r1"));
}

/// The open channel's footers: root id, unread replies and mentions.
fn footers(update: Option<ChannelUpdate>) -> Vec<(String, usize, usize)> {
    let posts = match update {
        Some(ChannelUpdate::Patch { updated, .. }) => updated,
        Some(ChannelUpdate::Replace(model)) => model.posts,
        None => return Vec::new(),
    };
    posts
        .iter()
        .filter_map(|post| Some((post.id.to_string(), post.replies.as_ref()?)))
        .map(|(id, replies)| (id, replies.unread_replies, replies.unread_mentions))
        .collect()
}

/// A thread's footer in the channel says how many of its replies are new,
/// and only the rows whose count moved are drawn again.
#[test]
fn a_footer_counts_its_threads_new_replies() {
    let mut live = on_team();
    live.open(ChannelRow::new("c1", "town", ChannelKind::Public));
    live.apply(&list(&[("root", 25, 0, 0), ("other", 25, 3, 0)]));
    let root = |id: &str, at| matty_api::models::Post {
        reply_count: 16,
        ..post(id, "ada", at, "")
    };
    let posts = ChangeSet::Posts {
        channel_id: "c1".into(),
        posts: Arc::from(vec![root("root", 1), root("other", 2), root("quiet", 3)]),
    };
    let count = |id: &str, replies, mentions| (id.to_owned(), replies, mentions);
    assert_eq!(
        footers(live.apply(&posts).channel),
        [
            count("root", 0, 0),
            count("other", 3, 0),
            count("quiet", 0, 0)
        ],
        "one the user does not follow has none"
    );
    let unread = live.apply(&list(&[("root", 25, 11, 2), ("other", 25, 3, 0)]));
    assert!(matches!(unread.channel, Some(ChannelUpdate::Patch { .. })));
    assert_eq!(footers(unread.channel), [count("root", 11, 2)]);
    // The same list again draws nothing.
    let same = live.apply(&list(&[("root", 25, 11, 2), ("other", 25, 3, 0)]));
    assert_eq!(same.channel, None);
    // Read here, at once; then elsewhere or unfollowed, with the list.
    assert_eq!(
        footers(live.see_thread("root").channel),
        [count("root", 0, 0)]
    );
    let gone = live.apply(&list(&[("root", 95, 0, 0)]));
    assert_eq!(footers(gone.channel), [count("other", 0, 0)]);
    // Marked unread again.
    let marked = live.apply(&list(&[("root", 80, 1, 0)]));
    assert_eq!(footers(marked.channel), [count("root", 1, 0)]);
}
