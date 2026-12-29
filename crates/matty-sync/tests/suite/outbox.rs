//! Sending through the outbox (#38), against a mock server.

use std::time::Duration;

use matty_api::ws::{Posted, WsEvent};
use matty_store::Store;
use matty_sync::{ChangeSet, Command, CommandError, Connection};
use serde_json::{Value, json};
use wiremock::ResponseTemplate;

use crate::common::{
    self, ME, Response, connected, created, made, next, on, refused, request, server, spawned_over,
    wait_for,
};

fn send() -> Command {
    post_in("c1", "me:1", "hello")
}

fn window(change: &ChangeSet) -> Vec<String> {
    match change {
        ChangeSet::Posts { posts, .. } => posts.iter().map(|p| p.id.clone()).collect(),
        _ => Vec::new(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_send_keeps_its_text_and_a_retry_sends_it() {
    let server = server().await;
    // A refusal, not a server fault: it waits for Retry.
    request("POST", "posts")
        .respond_with(refused(400, "api.post.create_post.bad", "Bad post."))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    on(&server, "POST", "posts").answer(created()).await;
    let (sync, changes) = connected(&server).await;

    sync.send(send());
    let ChangeSet::Posts { posts, .. } = next(&changes, |c| window(c) == ["me:1"]).await else {
        unreachable!()
    };
    assert_eq!(posts[0].message, "hello");
    let sends = wait_for!(
        changes, ChangeSet::Outbox { sends, .. }
            if sends.first().is_some_and(|s| s.last_error.is_some()) => sends
    );
    assert_eq!(sends[0].message, "hello");
    assert_eq!(sends[0].attempts, 1);
    assert_eq!(sends[0].last_error.as_deref(), Some("Bad post."));

    sync.send(Command::Retry {
        pending_post_id: "me:1".into(),
    });
    // The outbox empties, then the row carries the server's id.
    wait_for!(changes, ChangeSet::Outbox { sends, .. } if sends.is_empty());
    next(&changes, |c| window(c) == ["server1"]).await;
}

/// A send on its way may already be on the server, so it can be neither
/// changed nor dropped until it comes back.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_on_its_way_cannot_be_edited_or_discarded() {
    let server = server().await;
    on(&server, "POST", "posts")
        .answer(created().set_delay(Duration::from_millis(700)))
        .await;
    let (sync, changes) = connected(&server).await;
    sync.send(send());
    // On its way: one attempt started.
    wait_for!(
        changes, ChangeSet::Outbox { sends, .. }
            if sends.first().is_some_and(|s| s.attempts == 1)
    );
    sync.send(Command::EditPost {
        post_id: "me:1".into(),
        message: "changed".into(),
        file_ids: None,
    });
    sync.send(Command::Discard {
        pending_post_id: "me:1".into(),
    });
    sync.send(Command::DeletePost {
        post_id: "me:1".into(),
    });
    for _ in 0..3 {
        let refused = next(&changes, |c| matches!(c, ChangeSet::Failed(_))).await;
        assert_eq!(
            refused,
            ChangeSet::Failed(CommandError::NotSentYet {
                post_id: "me:1".into()
            })
        );
    }
    // Once sent, the edit goes through.
    next(&changes, |c| window(c) == ["server1"]).await;
    on(&server, "PUT", "posts/server1/patch")
        .once(json!({
            "id": "server1", "channel_id": "c1", "user_id": ME, "create_at": 100,
            "update_at": 200, "edit_at": 200, "message": "changed"
        }))
        .await;
    sync.send(Command::EditPost {
        post_id: "server1".into(),
        message: "changed".into(),
        file_ids: None,
    });
    wait_for!(
        changes, ChangeSet::Posts { posts, .. }
            if posts.first().is_some_and(|p| p.message == "changed")
    );
}

/// A reply whose thread is deleted before it goes is refused, but its text
/// stays with it: in the outbox, which says the thread is gone, and in the
/// open thread under the note that its message was deleted.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_reply_to_a_deleted_thread_keeps_its_text() {
    let server = server().await;
    let root = |delete_at: i64| matty_api::models::Post {
        id: "root".into(),
        channel_id: "c1".into(),
        user_id: "ada".into(),
        message: "Plan?".into(),
        create_at: 100,
        delete_at,
        ..Default::default()
    };
    on(&server, "POST", "posts")
        .answer(
            refused(
                400,
                "api.post.create_post.root_id.app_error",
                "Invalid RootId parameter.",
            )
            .set_delay(Duration::from_secs(1)),
        )
        .await;
    let (sync, changes) = connected(&server).await;
    sync.send(Command::Event(Box::new(WsEvent::Posted(Box::new(
        Posted {
            post: root(0),
            ..Default::default()
        },
    )))));
    sync.send(Command::OpenThread {
        root_id: "root".into(),
    });
    let mut reply = send();
    if let Command::SendPost { root_id, .. } = &mut reply {
        *root_id = "root".into();
    }
    sync.send(reply);
    wait_for!(
        changes, ChangeSet::Outbox { sends, .. }
            if sends.first().is_some_and(|s| s.attempts == 1)
    );
    sync.send(Command::Event(Box::new(WsEvent::PostDeleted(Box::new(
        root(200),
    )))));
    let posts = wait_for!(
        changes, ChangeSet::Thread { posts, .. }
            if posts[0].delete_at != 0 => posts
    );
    let shown: Vec<_> = posts
        .iter()
        .map(|p| (p.id.as_str(), p.message.as_str()))
        .collect();
    assert_eq!(shown, [("root", ""), ("me:1", "hello")]);
    let sends = wait_for!(
        changes, ChangeSet::Outbox { sends, .. }
            if sends.first().is_some_and(|s| s.last_error.is_some()) => sends
    );
    assert_eq!(sends[0].message, "hello");
    assert!(sends[0].root_gone);
}

/// A send still waiting its turn can be edited, keeping its place, or
/// discarded, before it goes (#195).
#[tokio::test(flavor = "multi_thread")]
async fn a_waiting_send_can_be_edited_or_discarded() {
    let server = server().await;
    on(&server, "POST", "posts")
        .answer(Echo(Duration::from_millis(800)))
        .await;
    let (sync, changes) = connected(&server).await;
    // The first goes at once; the others wait behind it.
    for (id, message) in [("me:1", "hello"), ("me:2", "second"), ("me:3", "third")] {
        sync.send(post_in("c1", id, message));
    }
    sync.send(Command::EditPost {
        post_id: "me:2".into(),
        message: "second, fixed".into(),
        file_ids: None,
    });
    sync.send(Command::Discard {
        pending_post_id: "me:3".into(),
    });
    // The edit and the discard are two commands, so a snapshot can show
    // the edit before the discard lands; wait for both.
    let sends = wait_for!(
        changes,
        ChangeSet::Outbox { sends, .. }
            if sends.iter().any(|s| s.message == "second, fixed") && sends.iter().all(|s| s.pending_post_id != "me:3")
            => sends
    );
    let queued: Vec<&str> = sends.iter().map(|s| s.pending_post_id.as_str()).collect();
    assert_eq!(queued, ["me:1", "me:2"]);
    wait_for!(changes, ChangeSet::Outbox { sends, .. } if sends.is_empty());
    assert_eq!(
        sent(&server).await,
        [
            ("c1".to_owned(), "hello".to_owned()),
            ("c1".to_owned(), "second, fixed".to_owned())
        ]
    );
}

/// Posts written while the server cannot take them are still sent after
/// the app is killed and launched again: each once, in order per channel
/// (#194).
#[tokio::test(flavor = "multi_thread")]
async fn queued_posts_survive_a_relaunch_and_go_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let path_on_disk = dir.path().join("account.sqlite");
    let written = [
        ("c1", "me:1", "one"),
        ("c2", "me:2", "two"),
        ("c1", "me:3", "three"),
        ("c2", "me:4", "four"),
        ("c1", "me:5", "five"),
    ];

    // First run: the server takes nothing, so everything stays queued.
    {
        let down = server().await;
        on(&down, "POST", "posts")
            .answer(refused(503, "app.busy", "Busy."))
            .await;
        let (sync, changes) = spawned_over(Store::open(&path_on_disk).unwrap(), &down);
        wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
        for (channel, id, message) in written {
            sync.send(post_in(channel, id, message));
        }
        wait_for!(
            changes, ChangeSet::Outbox { channel_id, sends }
                if channel_id == "c1" && sends.len() == 3
        );
        // Killed: the engine stops with nothing delivered.
        drop(sync);
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    {
        let store = Store::open(&path_on_disk).unwrap();
        let queued: Vec<String> = ["c1", "c2"]
            .into_iter()
            .flat_map(|c| matty_store::outbox::for_channel(store.conn(), c).unwrap())
            .map(|outgoing| outgoing.pending_post_id)
            .collect();
        assert_eq!(queued, ["me:1", "me:3", "me:5", "me:2", "me:4"]);
    }

    // Relaunch against a server that is back.
    let up = server().await;
    on(&up, "POST", "posts")
        .answer(Echo(Duration::from_millis(50)))
        .await;
    let (sync, changes) = spawned_over(Store::open(&path_on_disk).unwrap(), &up);
    tokio::time::timeout(Duration::from_secs(15), async {
        while sent(&up).await.len() < written.len() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    // Let anything extra arrive before counting.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let arrived = sent(&up).await;
    for channel in ["c1", "c2"] {
        let got: Vec<&str> = arrived
            .iter()
            .filter(|(c, _)| c == channel)
            .map(|(_, m)| m.as_str())
            .collect();
        let want: Vec<&str> = written
            .iter()
            .filter(|(c, _, _)| *c == channel)
            .map(|(_, _, m)| *m)
            .collect();
        assert_eq!(got, want, "{channel}");
    }
    drop(changes);
    drop(sync);
    let store = Store::open(&path_on_disk).unwrap();
    assert!(
        matty_store::outbox::channels(store.conn())
            .unwrap()
            .is_empty()
    );
}

fn post_in(channel: &str, id: &str, message: &str) -> Command {
    Command::SendPost {
        pending_post_id: id.into(),
        channel_id: channel.into(),
        root_id: String::new(),
        message: message.into(),
        file_ids: Vec::new(),
        local_files: Vec::new(),
        props: Default::default(),
        kind: String::new(),
        priority: None,
    }
}

/// Creates whatever post it is sent, as the server would, after a pause.
struct Echo(Duration);

impl Response for Echo {
    fn answers(self, asked: wiremock::MockBuilder) -> wiremock::Mock {
        asked.respond_with(self)
    }
}

impl wiremock::Respond for Echo {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
        let pending = body["pending_post_id"].as_str().unwrap_or_default();
        made(json!({
            "id": format!("s-{pending}"), "channel_id": body["channel_id"], "user_id": ME,
            "create_at": 100, "update_at": 100, "message": body["message"],
            "pending_post_id": pending
        }))
        .set_delay(self.0)
    }
}

/// The posts the server was sent, as (channel, message), in arrival order.
async fn sent(server: &wiremock::MockServer) -> Vec<(String, String)> {
    let bodies = common::sent(server, "POST", "/api/v4/posts").await;
    let text = |body: &Value, key: &str| body[key].as_str().unwrap().to_owned();
    bodies
        .iter()
        .map(|body| (text(body, "channel_id"), text(body, "message")))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_fault_is_tried_again_without_retry() {
    let server = server().await;
    request("POST", "posts")
        .respond_with(refused(503, "app.busy", "Busy."))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    on(&server, "POST", "posts").answer(created()).await;
    let (sync, changes) = connected(&server).await;
    sync.send(send());
    // No failure shows: after a pause the same send goes again.
    next(&changes, |c| window(c) == ["server1"]).await;
}

/// The channel's posts since a time, for a send that is tried again.
async fn since_answers(server: &wiremock::MockServer, posts: &[Value]) {
    let by_id: serde_json::Map<String, Value> = posts
        .iter()
        .map(|post| (post["id"].as_str().unwrap().to_owned(), post.clone()))
        .collect();
    let order: Vec<&String> = by_id.keys().collect();
    request("GET", "channels/c1/posts")
        .and(wiremock::matchers::query_param_contains("since", ""))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "order": order, "posts": by_id
        })))
        .mount(server)
        .await;
}

/// The first answer to a post is lost on the way back.
async fn answer_lost(server: &wiremock::MockServer) {
    request("POST", "posts")
        .respond_with(refused(504, "gateway", "Timed out."))
        .up_to_n_times(1)
        .mount(server)
        .await;
}

/// The server kept the message, but its answer never came: trying again
/// finds it there and does not post it a second time.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_whose_answer_was_lost_is_not_posted_twice() {
    let server = server().await;
    answer_lost(&server).await;
    on(&server, "POST", "posts").answer(created()).await;
    since_answers(
        &server,
        &[json!({
            "id": "kept", "channel_id": "c1", "user_id": ME, "message": "hello",
            "create_at": matty_store::posts::now_ms(), "update_at": 100
        })],
    )
    .await;
    let (sync, changes) = connected(&server).await;
    sync.send(send());
    next(&changes, |c| window(c) == ["kept"]).await;
    assert_eq!(post_requests(&server).await, 1);
}

/// The same text sent just before is another message, so it does not stand
/// in for one whose answer was lost.
#[tokio::test(flavor = "multi_thread")]
async fn a_lost_send_is_not_mistaken_for_the_same_text_before_it() {
    let server = server().await;
    let first = json!({
        "id": "first", "channel_id": "c1", "user_id": ME, "message": "hello",
        "create_at": matty_store::posts::now_ms(), "update_at": 100, "pending_post_id": "me:1"
    });
    request("POST", "posts")
        .respond_with(made(first.clone()))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    answer_lost(&server).await;
    on(&server, "POST", "posts")
        .answer(made(json!({
            "id": "second", "channel_id": "c1", "user_id": ME, "message": "hello",
            "create_at": matty_store::posts::now_ms() + 1, "update_at": 100,
            "pending_post_id": "me:2"
        })))
        .await;
    let mut listed = first;
    listed["pending_post_id"] = "".into();
    since_answers(&server, &[listed]).await;
    let (sync, changes) = connected(&server).await;
    sync.send(send());
    sync.send(post_in("c1", "me:2", "hello"));
    next(&changes, |c| window(c) == ["first", "second"]).await;
    assert_eq!(post_requests(&server).await, 3);
}

/// Two sends in one channel reach the server in the order they were
/// written, even when the first is slow.
#[tokio::test(flavor = "multi_thread")]
async fn sends_in_a_channel_go_one_at_a_time_in_order() {
    let server = server().await;
    on(&server, "POST", "posts")
        .answer(created().set_delay(Duration::from_millis(500)))
        .await;
    let (sync, changes) = connected(&server).await;
    sync.send(send());
    sync.send(post_in("c1", "me:2", "second"));
    // While the first is on its way, the second waits.
    tokio::time::sleep(Duration::from_millis(250)).await;
    assert_eq!(post_requests(&server).await, 1);
    wait_for!(changes, ChangeSet::Outbox { sends, .. } if sends.is_empty());
    let sent = sent(&server).await;
    let messages: Vec<&str> = sent.iter().map(|(_, message)| message.as_str()).collect();
    assert_eq!(messages, ["hello", "second"]);
}

/// Undo send (#1489): a held post waits, can be taken back, and goes on
/// its own once the hold ends.
#[tokio::test(flavor = "multi_thread")]
async fn a_held_send_waits_and_can_be_taken_back() {
    let server = server().await;
    on(&server, "POST", "posts").answer(created()).await;
    let (sync, changes) = connected(&server).await;
    sync.send(Command::HoldPost {
        pending_post_id: "me:1".into(),
        seconds: 1,
    });
    sync.send(send());
    next(&changes, |c| window(c) == ["me:1"]).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(post_requests(&server).await, 0);
    // Taken back: it never goes.
    sync.send(Command::Discard {
        pending_post_id: "me:1".into(),
    });
    tokio::time::sleep(Duration::from_millis(1200)).await;
    assert_eq!(post_requests(&server).await, 0);
    // Held and left alone: it goes once the hold ends.
    sync.send(Command::HoldPost {
        pending_post_id: "me:2".into(),
        seconds: 1,
    });
    sync.send(post_in("c1", "me:2", "second"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(post_requests(&server).await, 0);
    next(&changes, |c| window(c) == ["server1"]).await;
    assert_eq!(post_requests(&server).await, 1);
}

async fn post_requests(server: &wiremock::MockServer) -> usize {
    sent(server).await.len()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_posts_properties_reach_the_server() {
    let server = server().await;
    on(&server, "POST", "posts").answer(created()).await;
    let (sync, changes) = connected(&server).await;
    sync.send(Command::SendPost {
        pending_post_id: "me:3".into(),
        channel_id: "c1".into(),
        root_id: String::new(),
        message: "see https://github.com/karyalabs/matty".into(),
        file_ids: Vec::new(),
        local_files: Vec::new(),
        props: [("remove_link_preview".to_owned(), "true".into())].into(),
        kind: String::new(),
        priority: None,
    });
    wait_for!(changes, ChangeSet::Outbox { sends, .. } if sends.is_empty());
    let bodies = common::sent(&server, "POST", "/api/v4/posts").await;
    assert_eq!(bodies[0]["props"]["remove_link_preview"], "true");
}

/// Signing out drops what is still queued, so a later sign in to the same
/// cache sends nothing written in this session (#194).
#[tokio::test(flavor = "multi_thread")]
async fn sign_out_clears_the_outbox() {
    let dir = tempfile::tempdir().unwrap();
    let path_on_disk = dir.path().join("account.sqlite");
    let down = server().await;
    on(&down, "POST", "posts")
        .answer(refused(503, "app.busy", "Busy."))
        .await;
    let (sync, changes) = spawned_over(Store::open(&path_on_disk).unwrap(), &down);
    wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
    sync.send(post_in("c1", "me:1", "one"));
    sync.send(post_in("c2", "me:2", "two"));
    wait_for!(
        changes, ChangeSet::Outbox { channel_id, sends }
            if channel_id == "c2" && sends.len() == 1
    );
    sync.send(Command::SignOut);
    wait_for!(changes, ChangeSet::Connection(Connection::SignedOut));
    drop(changes);
    drop(sync);
    tokio::time::sleep(Duration::from_millis(300)).await;
    let store = Store::open(&path_on_disk).unwrap();
    assert!(
        matty_store::outbox::channels(store.conn())
            .unwrap()
            .is_empty()
    );
    assert!(
        matty_store::posts::post(store.conn(), "me:1")
            .unwrap()
            .is_none()
    );
}

/// A file attached while offline waits in the outbox by its path; once
/// the post goes, the file uploads first and the post carries its id
/// (#194). One no longer on disk fails the send for the user to see.
#[tokio::test(flavor = "multi_thread")]
async fn files_attached_offline_upload_before_their_post() {
    let server = server().await;
    on(&server, "POST", "files")
        .answer(made(json!({
            "file_infos": [{"id": "f9", "name": "notes.txt", "size": 5}],
            "client_ids": ["x"]
        })))
        .await;
    on(&server, "POST", "posts").answer(created()).await;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notes.txt");
    std::fs::write(&file, b"notes").unwrap();
    let (sync, changes) = connected(&server).await;

    sync.send(send_with("me:1", vec![file]));
    wait_for!(changes, ChangeSet::Outbox { sends, .. } if sends.is_empty());
    let requests = server.received_requests().await.unwrap();
    let paths: Vec<&str> = requests.iter().map(|r| r.url.path()).collect();
    let files_at = paths.iter().position(|p| *p == "/api/v4/files").unwrap();
    let post_at = paths.iter().position(|p| *p == "/api/v4/posts").unwrap();
    assert!(files_at < post_at, "{paths:?}");
    let body: serde_json::Value = serde_json::from_slice(&requests[post_at].body).unwrap();
    assert_eq!(body["file_ids"], json!(["f9"]));

    sync.send(send_with("me:2", vec![dir.path().join("gone.txt")]));
    let sends = wait_for!(
        changes, ChangeSet::Outbox { sends, .. }
            if sends.first().is_some_and(|s| s.last_error.is_some()) => sends
    );
    assert!(
        sends[0]
            .last_error
            .as_deref()
            .is_some_and(|e| e.contains("gone.txt")),
        "{sends:?}"
    );
    assert_eq!(post_requests(&server).await, 1);
}

fn send_with(id: &str, local_files: Vec<std::path::PathBuf>) -> Command {
    Command::SendPost {
        pending_post_id: id.into(),
        channel_id: "c1".into(),
        root_id: String::new(),
        message: "with a file".into(),
        file_ids: Vec::new(),
        local_files,
        props: Default::default(),
        kind: String::new(),
        priority: None,
    }
}

/// While the database cannot take a message, it waits and is stored and sent
/// once it can: the composer it came from is already empty.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_the_database_could_not_store_is_tried_again() {
    let server = server().await;
    on(&server, "POST", "posts").answer(created()).await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    let other = Store::open(&path).unwrap();
    let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    wait_for!(
        changes,
        ChangeSet::Connection(matty_sync::Connection::Loaded)
    );
    other
        .conn()
        .execute_batch(
            "CREATE TRIGGER full BEFORE INSERT ON outbox
             BEGIN SELECT RAISE(ABORT, 'disk full'); END",
        )
        .unwrap();
    // Without an id, as the composer often sends.
    sync.send(post_in("c1", "", "hello"));
    tokio::time::sleep(Duration::from_millis(300)).await;
    other.conn().execute_batch("DROP TRIGGER full").unwrap();
    wait_for!(changes, ChangeSet::Outbox { sends, .. } if !sends.is_empty());
    let posted = async || common::times_asked(&server, "/api/v4/posts").await == 1;
    assert!(common::until(posted).await);
}

/// Sends without an id of their own that are asked for at the same moment
/// all go.
#[tokio::test(flavor = "multi_thread")]
async fn sends_in_the_same_millisecond_are_all_sent() {
    let server = server().await;
    on(&server, "POST", "posts")
        .answer(Echo(Duration::ZERO))
        .await;
    let (sync, _changes) = connected(&server).await;
    for i in 0..20 {
        sync.send(post_in("c1", "", &format!("message {i}")));
    }
    assert!(common::until(async || sent(&server).await.len() == 20).await);
}

/// The user signs in again after their session has ended, and does not have to
/// send again what they wrote meanwhile.
#[tokio::test(flavor = "multi_thread")]
async fn a_send_that_met_an_ended_session_is_not_refused() {
    let over = "api.context.session_expired.app_error";
    let server = server().await;
    request("POST", "posts")
        .respond_with(refused(401, over, "Invalid or expired session."))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    on(&server, "POST", "posts").answer(created()).await;
    let (sync, changes) = connected(&server).await;
    sync.send(send());
    next(&changes, |c| window(c) == ["server1"]).await;
}
