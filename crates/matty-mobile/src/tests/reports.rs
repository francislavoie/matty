//! What the app shows after the engine reports something the demo workspace,
//! without a server, never has.

use std::sync::Arc;
use std::time::Duration;

use matty_api::models::{Channel, ChannelStats, Draft, Post};
use matty_api::ws::ConnectionState;
use matty_model::sidebar::{SidebarChannel, SidebarSection, TeamWithUnreads, Unreads};
use matty_sync::{ChangeSet, Connection, Listing, Outgoing};

use super::{App, config, keep, messages, plain, send};
use crate::api::actions;
use crate::api::rows::{ActivityKind, ActivityRow, ChannelRow, CoreEvent, PostRow};
use crate::session::{DEMO_KEY, session};

/// The demo once it has nothing more to say, and one of its channels.
fn settled() -> (App, String) {
    let app = App::open();
    let channel = app.channels().remove(0).id;
    quiet(&app);
    (app, channel)
}

/// What the app was told until nothing more came.
fn quiet(app: &App) -> Vec<CoreEvent> {
    std::iter::from_fn(|| app.events.recv_timeout(Duration::from_millis(300)).ok())
        .inspect(keep)
        .collect()
}

fn channel(id: &str, kind: &str, last_post_at: i64, active_at: i64) -> SidebarChannel {
    SidebarChannel {
        id: id.to_lowercase(),
        kind: kind.into(),
        name: id.to_lowercase(),
        display_name: id.into(),
        dm_user_id: None,
        dm_user: None,
        unreads: Unreads::default(),
        muted: false,
        last_post_at,
        active_at,
        last_viewed_at: 0,
        shared: false,
        purpose: String::new(),
    }
}

fn section(kind: &str, sorting: &str, channels: Vec<SidebarChannel>) -> SidebarSection {
    SidebarSection {
        id: format!("{kind}-{sorting}"),
        kind: kind.into(),
        display_name: kind.into(),
        sorting: sorting.into(),
        collapsed: false,
        muted: false,
        channels,
    }
}

/// The names in each section, and the direct messages.
fn home(events: Vec<CoreEvent>) -> (Vec<String>, Vec<ChannelRow>) {
    let names = |rows: &[ChannelRow]| {
        let names: Vec<_> = rows.iter().map(|row| row.name.as_str()).collect();
        names.join(" ")
    };
    let home = events.into_iter().find_map(|event| match event {
        CoreEvent::Home {
            sections, messages, ..
        } => Some((
            sections.iter().map(|s| names(&s.channels)).collect(),
            messages,
        )),
        _ => None,
    });
    home.expect("a home screen")
}

#[test]
fn mentions_from_while_the_phone_was_away_are_looked_for() {
    let (app, _) = settled();
    session().forget_mentions();
    session().apply(ChangeSet::Connection(Connection::Socket(
        ConnectionState::Connected {
            connection_id: "again".into(),
        },
    )));
    let asked = quiet(&app);
    assert!(
        asked
            .iter()
            .any(|event| matches!(event, CoreEvent::Activity { .. }))
    );
}

#[test]
fn replies_show_in_their_channel_without_collapsed_threads() {
    let _app = settled();
    session().take(vec![
        config(),
        ChangeSet::AccountPreferences([].into()),
        ChangeSet::CollapsedThreads(false),
    ]);
    let post = |id: &str, root_id: &str| Post {
        id: id.into(),
        root_id: root_id.into(),
        channel_id: "c1".into(),
        message: id.into(),
        reply_count: 1,
        create_at: 1,
        ..Post::default()
    };
    let events = session().apply(ChangeSet::Posts {
        channel_id: "c1".into(),
        posts: Arc::new([post("root", ""), post("reply", "root")]),
    });
    // The app knows which thread the reply is in before it can be tapped.
    let [
        CoreEvent::InThread { post_id, root_id },
        CoreEvent::Channel { id, .. },
    ] = &events[..]
    else {
        panic!("{events:?}");
    };
    assert_eq!((post_id.as_str(), root_id.as_str()), ("reply", "root"));
    let rows: Vec<_> = messages(id).iter().map(|p| (plain(p), p.replies)).collect();
    assert_eq!(rows, [("root".into(), 1), ("reply".into(), 0)]);
}

#[test]
fn messages_for_a_channel_that_closed_are_left_alone() {
    let _app = settled();
    let posts = || ChangeSet::Posts {
        channel_id: "c1".into(),
        posts: Arc::new([Post {
            id: "late".into(),
            channel_id: "c1".into(),
            create_at: 1,
            ..Post::default()
        }]),
    };
    session().apply(posts());
    session().close_channel("c1".into());
    // The engine had this on its way when it was told to stop.
    let events = session().take_late(posts());
    assert!(events.is_empty(), "{events:?}");
    // Nothing of the channel is kept either, to be drawn at every change.
    let events = session().apply(ChangeSet::Presence(Vec::new().into()));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, CoreEvent::Channel { .. })),
        "{events:?}"
    );
}

#[test]
fn sections_and_direct_messages_are_in_the_desktops_order() {
    let _app = settled();
    let team_id = session().team();
    let shared = |id: &str, active_at| channel(id, "O", 0, active_at);
    let three = || vec![shared("Zoo", 2), shared("Ant", 1), shared("bee", 3)];
    let (sections, messages) = home(session().apply(ChangeSet::Sidebar {
        team_id,
        sections: Arc::new([
            section("channels", "", three()),
            section("custom", "alpha", three()),
            section("custom", "recent", three()),
            section("custom", "manual", three()),
            section(
                "direct_messages",
                "",
                vec![
                    // Its newest message is a reply in a thread.
                    channel("replied", "D", 9, 1),
                    channel("written", "D", 5, 5),
                    channel("started", "D", 0, 7),
                ],
            ),
        ]),
    }));
    assert_eq!(
        sections,
        [
            "Ant bee Zoo",
            "Ant bee Zoo",
            "bee Zoo Ant",
            "Zoo Ant bee",
            "started written replied"
        ]
    );
    let messages: Vec<_> = messages
        .iter()
        .map(|row| (row.name.as_str(), row.last_post_at))
        .collect();
    // With the time of the message that shows.
    assert_eq!(messages, [("started", 0), ("written", 5), ("replied", 1)]);
}

#[test]
fn a_team_the_user_left_takes_its_channels_along() {
    let _app = settled();
    let team_id = session().team();
    let drafts = |events: Vec<CoreEvent>| {
        let drafts = events.into_iter().find_map(|event| match event {
            CoreEvent::Drafts { rows } => Some(rows.len()),
            _ => None,
        });
        drafts.unwrap()
    };
    let team = |id: &str| TeamWithUnreads {
        id: id.into(),
        name: id.into(),
        display_name: id.into(),
        has_unreads: false,
        mentions: 0,
        wide_mentions: 0,
        icon: 0,
        group_constrained: false,
    };
    session().apply(ChangeSet::Unreads {
        teams: Arc::new([team(&team_id), team("left")]),
    });
    session().apply(ChangeSet::Sidebar {
        team_id: "left".into(),
        sections: Arc::new([section("channels", "", vec![channel("c9", "O", 0, 0)])]),
    });
    let draft = Draft {
        message: "Hello".into(),
        ..Draft::default()
    };
    let before = drafts(session().apply(ChangeSet::Draft {
        channel_id: "c9".into(),
        root_id: String::new(),
        draft: Some(Arc::new(draft)),
        saved_here: true,
    }));
    let after = drafts(session().apply(ChangeSet::Unreads {
        teams: Arc::new([team(&team_id)]),
    }));
    assert_eq!(before - after, 1);
}

#[test]
fn the_count_of_pinned_messages_follows() {
    let (app, channel) = settled();
    let id = "c1";
    let about = |events: Vec<CoreEvent>| {
        events.into_iter().find_map(|event| match event {
            CoreEvent::About { about, .. } => Some(about.pinned),
            _ => None,
        })
    };
    session().apply(ChangeSet::Channel {
        channel: Arc::new(Channel {
            id: id.into(),
            ..Channel::default()
        }),
        member: None,
    });
    session().apply(ChangeSet::Stats(Arc::new(ChannelStats {
        channel_id: id.into(),
        pinnedpost_count: 5,
        ..ChannelStats::default()
    })));
    // One that is not on the phone, or was deleted.
    let unpinned = session().apply(ChangeSet::PinCount {
        channel_id: id.into(),
        delta: -1,
    });
    assert_eq!(about(unpinned), Some(4));

    // The user's own is counted once.
    actions::open_channel(channel.clone());
    let post = app.posts(&channel, |posts| !posts.is_empty()).remove(0).id;
    quiet(&app);
    session().apply(ChangeSet::Stats(Arc::new(ChannelStats {
        channel_id: channel,
        pinnedpost_count: 5,
        ..ChannelStats::default()
    })));
    for (pinned, count) in [(true, 6), (false, 5)] {
        actions::set_pinned(post.clone(), pinned);
        assert_eq!(about(quiet(&app)), Some(count));
    }
}

/// The texts in each list of messages in `events`, and under direct messages.
fn listed(events: &[CoreEvent]) -> Vec<String> {
    let texts = |list: &str, rows: &[ActivityRow]| {
        let spans = rows.iter().flat_map(|row| &row.spans);
        let texts: Vec<_> = spans.map(|span| span.text.as_str()).collect();
        format!("{list}: {}", texts.join(" "))
    };
    let mut lists: Vec<String> = events
        .iter()
        .filter_map(|event| match event {
            CoreEvent::Found { rows, .. } => Some(texts("found", rows)),
            CoreEvent::Saved { rows } => Some(texts("saved", rows)),
            CoreEvent::Pinned { rows, .. } => Some(texts("pinned", rows)),
            CoreEvent::Home { messages, .. } => Some(format!("home: {}", messages[0].preview)),
            _ => None,
        })
        .collect();
    lists.sort();
    lists
}

#[test]
fn an_edit_or_a_delete_reaches_every_list() {
    let app = App::open();
    let mention = app.until(|event| match event {
        CoreEvent::Activity { rows, .. } => {
            let mut rows = rows.into_iter();
            rows.find(|row| row.kind == ActivityKind::Mention)
        }
        _ => None,
    });
    let mention = mention.post_id;
    quiet(&app);
    let events = session().apply(ChangeSet::PostChanged(Arc::new(Post {
        id: mention.clone(),
        delete_at: 2,
        ..Post::default()
    })));
    let left = events.iter().find_map(|event| match event {
        CoreEvent::Activity { rows, .. } => Some(rows),
        _ => None,
    });
    assert!(left.unwrap().iter().all(|row| row.post_id != mention));

    let post = |message: &str| Post {
        id: "p1".into(),
        channel_id: "d1".into(),
        message: message.into(),
        is_pinned: true,
        create_at: 1,
        ..Post::default()
    };
    let posts: Arc<[Post]> = Arc::new([post("Old")]);
    let list = |listing| ChangeSet::Listing {
        listing,
        posts: posts.clone(),
    };
    for change in [
        ChangeSet::Sidebar {
            team_id: session().team(),
            sections: Arc::new([section(
                "direct_messages",
                "",
                vec![channel("d1", "D", 1, 1)],
            )]),
        },
        ChangeSet::Previews(posts.clone()),
        ChangeSet::Saved(Arc::new(["p1".into()])),
        list(Listing::Saved),
        list(Listing::Pinned {
            channel_id: "d1".into(),
        }),
    ] {
        session().apply(change);
    }
    session().find(&posts);
    let changed = |post| session().apply(ChangeSet::PostChanged(Arc::new(post)));
    assert_eq!(
        listed(&changed(post("New"))),
        ["found: New", "home: New", "pinned: New", "saved: New"]
    );
    let deleted = Post {
        delete_at: 2,
        ..post("New")
    };
    assert_eq!(
        listed(&changed(deleted)),
        ["found: ", "home: ", "pinned: ", "saved: "]
    );
}

/// Under the conversation it was in is then the message before it.
#[test]
fn the_message_before_a_deleted_one_is_previewed() {
    let app = App::open();
    let conversation = |ready: &dyn Fn(&ChannelRow) -> bool| {
        app.until(|event| match event {
            CoreEvent::Home { messages, .. } => messages.into_iter().find(|row| ready(row)),
            _ => None,
        })
    };
    let before = conversation(&|row| row.name == "Lena" && !row.preview.is_empty());
    let write = |text: &str| {
        send(DEMO_KEY, &before.id, "", text, Vec::new());
    };
    actions::open_channel(before.id.clone());
    write("Oops");
    let sent = |posts: &[PostRow]| {
        posts
            .last()
            .is_some_and(|p| p.source == "Oops" && !p.sending)
    };
    let post = app.posts(&before.id, sent).pop().unwrap();
    actions::delete_message(post.id);
    conversation(&|row| row.id == before.id && row.preview == before.preview);
}

#[test]
fn sending_draws_only_the_channel_it_is_sent_to() {
    let _app = settled();
    let post = |id: &str, channel_id: &str, root_id: &str| Post {
        id: id.into(),
        channel_id: channel_id.into(),
        root_id: root_id.into(),
        ..Post::default()
    };
    for id in ["c1", "c2"] {
        let root = format!("root of {id}");
        session().apply(ChangeSet::Posts {
            channel_id: id.into(),
            posts: Arc::new([post(&root, id, "")]),
        });
        session().apply(ChangeSet::Thread {
            root_id: root.clone(),
            posts: Arc::new([post(&root, id, ""), post("reply", id, &root)]),
            older: false,
            failed: false,
        });
    }
    let events = session().apply(ChangeSet::Outbox {
        channel_id: "c1".into(),
        sends: Arc::new([Outgoing {
            pending_post_id: "root of c1".into(),
            channel_id: "c1".into(),
            last_error: Some("Too long".into()),
            ..Outgoing::default()
        }]),
    });
    let drawn: Vec<&str> = events
        .iter()
        .filter_map(|event| match event {
            CoreEvent::Channel { id, .. } | CoreEvent::Thread { root_id: id, .. } => {
                Some(id.as_str())
            }
            _ => None,
        })
        .collect();
    assert_eq!(drawn, ["c1", "root of c1"]);
}

#[test]
fn someones_picture_comes_when_a_row_asks_for_it() {
    let (app, channel) = settled();
    actions::load_members(channel);
    let someone = app.until(|event| match event {
        CoreEvent::Members { rows, .. } => rows.into_iter().next().map(|row| row.id),
        _ => None,
    });
    actions::need_avatar(someone.clone());
    // Asked for once more, it is not loaded again.
    actions::need_avatar(someone.clone());
    let pictures = quiet(&app)
        .into_iter()
        .filter(|event| matches!(event, CoreEvent::Avatar { user_id, .. } if *user_id == someone))
        .count();
    assert_eq!(pictures, 1, "one picture of one person");
}
