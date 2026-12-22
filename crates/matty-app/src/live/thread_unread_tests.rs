//! What is unread in a followed thread, where it shows outside the Threads
//! list: the footer under its root.

use std::sync::Arc;

use matty_sync::{ChangeSet, ThreadSummary};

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
