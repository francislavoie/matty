//! Where a link goes once it reaches the window (#2458): a group-message
//! link in the web app's order, and a card's link as a message's.

use std::sync::Arc;

use gpui_kit::{Entity, VisualTestContext};
use matty_api::models::User;
use matty_sync::ChangeSet;
use matty_sync::Command;
use matty_sync::LinkAnswer;
use matty_sync::LinkQuery;
use matty_sync::Request;

use super::MainWindow;
use crate::live::tests::{channel, section};

/// The commands the window has sent sync so far.
fn sent(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<Command> {
    let sent = view.read_with(cx, |this, _| {
        this.live.as_ref().expect("signed in").sent.borrow().clone()
    });
    sent.to_vec()
}

/// Whether sync was asked to find `query`.
fn asked(sent: &[Command], query: &LinkQuery) -> bool {
    sent.iter().any(|command| {
        matches!(
            command,
            Command::ResolveLink { query: asked } if asked == query
        )
    })
}

/// The group messages the window asked sync to open, by their people.
fn group_messages(sent: &[Command]) -> Vec<Vec<String>> {
    sent.iter()
        .filter_map(|command| match command {
            Command::Request(Request::OpenDirect { user_ids }) => Some(user_ids.clone()),
            _ => None,
        })
        .collect()
}

/// Team t1's sidebar with a group message per name, each named as its
/// id.
fn group_messages_named(names: &[&str]) -> ChangeSet {
    ChangeSet::Sidebar {
        team_id: "t1".into(),
        sections: Arc::from(vec![section(
            "dms",
            names
                .iter()
                .map(|name| matty_model::sidebar::SidebarChannel {
                    name: (*name).into(),
                    ..channel(name, "G", 0, 0)
                })
                .collect(),
        )]),
    }
}

/// #2458, ask 2: a link to a group message opens the one loaded for the
/// team, else the server's channel of that name, else a new group message
/// with those people; a person Matty cannot find opens nothing.
#[gpui_kit::test]
fn a_group_message_link_opens_the_loaded_one_then_the_servers_then_a_new_one(
    cx: &mut gpui_kit::TestAppContext,
) {
    let (view, _sender, cx) = super::switch_tests::launch(cx);
    let link = "http://localhost/t1/messages/ana__ben";
    let query = LinkQuery::Channel {
        team_id: "t1".into(),
        name: "ana__ben".into(),
    };
    let people = ChangeSet::Users(Arc::from(vec![
        User {
            id: "u-ana".into(),
            username: "ana".into(),
            ..User::default()
        },
        User {
            id: "u-ben".into(),
            username: "ben".into(),
            ..User::default()
        },
    ]));

    // Nothing loaded: the server's channel of that name is asked for
    // first, and nobody is messaged yet.
    view.update_in(cx, |this, window, cx| {
        this.apply(&people, window, cx);
        this.open_deep_link(link, window, cx);
    });
    assert!(asked(&sent(&view, cx), &query), "the server is asked");
    assert!(group_messages(&sent(&view, cx)).is_empty(), "not yet");

    // The server has none: a new group message with Ana and Ben.
    view.update_in(cx, |this, window, cx| {
        this.link_resolved(query.clone(), None, window, cx)
    });
    assert_eq!(
        group_messages(&sent(&view, cx)),
        vec![vec!["u-ana".to_owned(), "u-ben".to_owned()]],
        "a new group message with those people"
    );

    // A person Matty cannot find: a notice, and nothing opened.
    let unknown = LinkQuery::Channel {
        team_id: "t1".into(),
        name: "ana__zed".into(),
    };
    view.update_in(cx, |this, window, cx| {
        this.open_deep_link("http://localhost/t1/messages/ana__zed", window, cx);
        this.link_resolved(unknown.clone(), None, window, cx);
    });
    assert!(asked(&sent(&view, cx), &unknown));
    assert_eq!(
        group_messages(&sent(&view, cx)).len(),
        1,
        "Zed is not found, so nothing opens"
    );
    assert!(
        view.read_with(cx, |this, cx| this.toasts.read(cx).contains(
            "error.Matty can't find @zed on this server, so it can't open that group message."
        )),
        "a notice names Zed"
    );

    // The server has a channel of that name, loaded under another: it
    // opens, and nobody is messaged.
    let channel = Arc::new(matty_api::models::Channel {
        id: "gm-1".into(),
        name: "ana__ben".into(),
        team_id: "t1".into(),
        kind: "G".into(),
        ..Default::default()
    });
    view.update_in(cx, |this, window, cx| {
        this.apply(&group_messages_named(&["gm-1"]), window, cx);
        this.open_deep_link(link, window, cx);
        this.link_resolved(
            query.clone(),
            Some(LinkAnswer::Channel(channel.clone())),
            window,
            cx,
        );
        assert_eq!(
            this.selected_channel.as_ref().map(AsRef::as_ref),
            Some("gm-1"),
            "the server's channel of that name opens"
        );
    });
    assert_eq!(group_messages(&sent(&view, cx)).len(), 1);

    // Loaded for the sidebar: it opens at once, and the server is not
    // asked again.
    view.update_in(cx, |this, window, cx| {
        this.apply(&group_messages_named(&["ana__ben", "gm-1"]), window, cx);
        this.open_deep_link(link, window, cx);
        assert_eq!(
            this.selected_channel.as_ref().map(AsRef::as_ref),
            Some("ana__ben"),
            "the loaded group message opens"
        );
    });
    let asks = sent(&view, cx)
        .iter()
        .filter(|command| matches!(command, Command::ResolveLink { .. }))
        .count();
    assert_eq!(asks, 3, "the server was asked three times in all");
}

/// #2458, asks 3 and 4: a card's link or a profile field's goes as a link
/// in the message body does: a post of this server is asked of sync, and a
/// website goes to the browser without a question to sync.
#[gpui_kit::test]
fn a_cards_link_opens_a_post_here_and_a_website_in_the_browser(cx: &mut gpui_kit::TestAppContext) {
    let (view, _sender, cx) = super::switch_tests::launch(cx);
    let post = "8xk4f1qjtbyzjm7ffwz3ipk3ya";
    view.update_in(cx, |this, window, cx| {
        this.open_deep_link(&format!("http://localhost/t1/pl/{post}"), window, cx)
    });
    assert!(asked(
        &sent(&view, cx),
        &LinkQuery::Post {
            post_id: post.into()
        }
    ));
    let before = sent(&view, cx).len();
    view.update_in(cx, |this, window, cx| {
        this.open_deep_link("https://example.com/a/page", window, cx)
    });
    assert_eq!(
        sent(&view, cx).len(),
        before,
        "a website asks sync nothing: the browser opens it"
    );
}

/// The people a group-message link named belong to that link alone: a
/// link clicked before the server answers does not message them when its
/// own channel is not found.
#[gpui_kit::test]
fn a_later_link_forgets_an_earlier_group_message(cx: &mut gpui_kit::TestAppContext) {
    let (view, _sender, cx) = super::switch_tests::launch(cx);
    let person = |id: &str, username: &str| User {
        id: id.into(),
        username: username.into(),
        ..User::default()
    };
    let people = ChangeSet::Users(Arc::from(vec![
        person("u-ana", "ana"),
        person("u-ben", "ben"),
    ]));
    view.update_in(cx, |this, window, cx| {
        this.apply(&people, window, cx);
        this.open_deep_link("http://localhost/t1/messages/ana__ben", window, cx);
        this.open_deep_link("http://localhost/t1/channels/gone", window, cx);
        let gone = LinkQuery::Channel {
            team_id: "t1".into(),
            name: "gone".into(),
        };
        this.link_resolved(gone, None, window, cx);
    });
    assert!(group_messages(&sent(&view, cx)).is_empty());
}

/// A profile field's link to a page of this server that Matty does not
/// show opens in the browser, as the same link in a message does.
#[gpui_kit::test]
fn a_profile_link_matty_cannot_show_opens_in_the_browser(cx: &mut gpui_kit::TestAppContext) {
    let (_view, _sender, cx) = super::switch_tests::launch(cx);
    let page = "http://localhost/t1/boards";
    cx.update(|_, cx| {
        let open = cx.global::<crate::profile::OpenLink>().0.clone();
        open.expect("signed in")(page.into(), cx);
    });
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some(page));
}

/// Follows a link to `r1`, a reply under `town-1`, in `channel`.
fn follow_reply_link(
    view: &Entity<MainWindow>,
    channel: matty_api::models::Channel,
    cx: &mut VisualTestContext,
) {
    view.update_in(cx, |this, window, cx| {
        this.open_deep_link("mattermost://localhost/t1/pl/r1", window, cx);
        let query = LinkQuery::Post {
            post_id: "r1".into(),
        };
        let answer = LinkAnswer::Post {
            channel: Arc::new(channel),
            root_id: "town-1".into(),
        };
        this.link_resolved(query, Some(answer), window, cx);
    });
}

fn town() -> matty_api::models::Channel {
    matty_api::models::Channel {
        id: "town".into(),
        name: "town".into(),
        team_id: "t1".into(),
        kind: "O".into(),
        ..Default::default()
    }
}

/// The thread sync was last asked to open.
fn thread_opened(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Option<String> {
    let opened = |command: &Command| match command {
        Command::OpenThread { root_id } => Some(root_id.clone()),
        _ => None,
    };
    sent(view, cx).iter().rev().find_map(opened)
}

/// The post the channel jumps to once its posts are there.
fn jumps_to(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Option<String> {
    let (pending, ..) = view.read_with(cx, |this, cx| this.channel.read(cx).jump_for_tests());
    pending.map(|post| post.to_string())
}

/// #2448: with collapsed reply threads a link to a reply goes to its
/// thread's root in the channel and opens the thread; without them the
/// channel shows the reply itself.
#[gpui_kit::test]
fn a_link_to_a_reply_opens_its_thread(cx: &mut gpui_kit::TestAppContext) {
    let (view, _sender, cx) = super::switch_tests::launch(cx);
    follow_reply_link(&view, town(), cx);
    assert_eq!(thread_opened(&view, cx), None);
    assert_eq!(jumps_to(&view, cx).as_deref(), Some("r1"));

    view.update_in(cx, |this, window, cx| {
        this.apply(&ChangeSet::CollapsedThreads(true), window, cx)
    });
    follow_reply_link(&view, town(), cx);
    assert_eq!(thread_opened(&view, cx).as_deref(), Some("town-1"));
    assert_eq!(jumps_to(&view, cx).as_deref(), Some("town-1"));
    assert!(view.read_with(cx, |this, _| this.right_pane_open));
}

/// A link to a reply in a channel the user is not in opens the thread
/// once they join, not before.
#[gpui_kit::test]
fn a_link_to_a_reply_opens_its_thread_after_joining(cx: &mut gpui_kit::TestAppContext) {
    let (view, _sender, cx) = super::switch_tests::launch(cx);
    view.update_in(cx, |this, window, cx| {
        this.apply(&ChangeSet::CollapsedThreads(true), window, cx)
    });
    let elsewhere = matty_api::models::Channel {
        id: "elsewhere".into(),
        name: "elsewhere".into(),
        ..town()
    };
    follow_reply_link(&view, elsewhere, cx);
    assert_eq!(thread_opened(&view, cx), None, "the join prompt is up");
    view.update_in(cx, |this, window, cx| {
        this.join_from_link(window, cx);
        this.open_channel("elsewhere".into(), window, cx);
        this.finish_link_jump(window, cx);
    });
    assert_eq!(thread_opened(&view, cx).as_deref(), Some("town-1"));
}

/// Jump on a quoted reply opens the reply's thread too.
#[gpui_kit::test]
fn a_quoted_reply_opens_its_thread(cx: &mut gpui_kit::TestAppContext) {
    let (view, _sender, cx) = super::switch_tests::launch(cx);
    let mut quoting = crate::live::tests::written("q1", "town", "ada", "look");
    quoting.metadata.embeds = serde_json::from_value(serde_json::json!([{
        "type": "permalink",
        "data": {
            "post_id": "r1",
            "channel_id": "general",
            "channel_type": "O",
            "post": {"id": "r1", "user_id": "ada", "root_id": "general-1", "message": "hi"},
        },
    }]))
    .unwrap();
    view.update_in(cx, |this, window, cx| {
        this.apply(&ChangeSet::CollapsedThreads(true), window, cx);
        this.show_channel("town".into(), window, cx);
        let posts = crate::live::tests::change::posts("town", [quoting]);
        this.apply(&posts, window, cx);
        this.channel.update(cx, |_, cx| {
            cx.emit(crate::channel::ChannelEvent::OpenPermalink {
                channel: "general".into(),
                post: "r1".into(),
            })
        });
    });
    cx.run_until_parked();
    assert_eq!(thread_opened(&view, cx).as_deref(), Some("general-1"));
    let shown = view.read_with(cx, |this, _| this.selected_channel.clone());
    assert_eq!(shown.as_deref(), Some("general"));
}

/// The people the window asked sync to add, by channel.
fn added(sent: &[Command]) -> Vec<(String, Vec<String>)> {
    sent.iter()
        .filter_map(|command| match command {
            Command::Request(Request::AddMembers {
                channel_id,
                user_ids,
            }) => Some((channel_id.clone(), user_ids.clone())),
            _ => None,
        })
        .collect()
}

/// Anyone can type a `matty://add-to-channel` link into a message, under
/// any words, so only the one the server offered adds people.
#[gpui_kit::test]
fn only_the_servers_offer_adds_people_to_a_channel(cx: &mut gpui_kit::TestAppContext) {
    use crate::window_host::WindowHost as _;
    let (view, _sender, cx) = super::switch_tests::launch(cx);
    let offer = "matty://add-to-channel/town/u-ana";
    let click = |url: &'static str, cx: &mut VisualTestContext| {
        view.update_in(cx, |this, window, cx| {
            this.open_link(url.into(), window, cx)
        });
        added(&sent(&view, cx))
    };
    assert!(click(offer, cx).is_empty(), "nothing was offered");

    let message = matty_api::models::Post {
        id: "e1".into(),
        channel_id: "town".into(),
        kind: crate::interactive::EPHEMERAL.into(),
        props: serde_json::from_value(serde_json::json!({
            "add_channel_member": { "not_in_channel_user_ids": ["u-ana"] }
        }))
        .unwrap(),
        ..Default::default()
    };
    view.update_in(cx, |this, window, cx| {
        this.apply(&ChangeSet::Ephemeral(Arc::new(message)), window, cx)
    });
    for other in [
        "matty://add-to-channel/town/u-eve",
        "matty://add-to-channel/town/u-ana,u-eve",
        "matty://add-to-channel/secret/u-ana",
    ] {
        assert!(click(other, cx).is_empty(), "{other}");
    }
    assert_eq!(
        click(offer, cx),
        [("town".to_owned(), vec!["u-ana".to_owned()])]
    );
}
