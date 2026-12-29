//! Commands the views send (#39), against a mock server.

use crate::common::{ME, connected, get, next, ok, on, refused, request, server, until, wait_for};
use matty_api::models::CustomStatus;
use matty_sync::{ChangeSet, Command, CommandError, Connection, Request};
use serde_json::json;
use wiremock::ResponseTemplate;

fn reactions(change: &ChangeSet) -> Option<Vec<String>> {
    match change {
        ChangeSet::Posts { posts, .. } => posts.first().map(|post| {
            post.metadata
                .reactions
                .iter()
                .map(|r| format!("{}:{}", r.user_id, r.emoji_name))
                .collect()
        }),
        _ => None,
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_reaction_is_undone() {
    let server = server().await;
    get(
        &format!("users/{ME}/channels/c1/posts/unread"),
        json!({"order": ["p1"], "posts": {"p1": {
            "id": "p1", "channel_id": "c1", "user_id": "u2", "create_at": 100,
            "update_at": 100, "message": "react to me"
        }}}),
    )
    .with_priority(1)
    .mount(&server)
    .await;
    on(&server, "POST", "reactions")
        .once(refused(
            403,
            "api.context.permissions.app_error",
            "No permission.",
        ))
        .await;
    let (sync, changes) = connected(&server).await;
    // Opening again publishes the window, whether or not its first
    // snapshot came before the load finished.
    sync.send(Command::OpenChannel {
        channel_id: "c1".into(),
    });
    next(&changes, |c| reactions(c).is_some()).await;

    sync.send(Command::ToggleReaction {
        post_id: "p1".into(),
        emoji_name: "+1".into(),
    });
    // Shown at once, then taken back when the server refuses.
    next(&changes, |c| {
        reactions(c).is_some_and(|r| r == [format!("{ME}:+1")])
    })
    .await;
    let refused = next(&changes, |c| matches!(c, ChangeSet::Failed(_))).await;
    assert!(matches!(
        refused,
        ChangeSet::Failed(CommandError::Server { action: "add reaction", target, error })
            if target == "p1" && error == "You don't have permission to do that."
    ));
    next(&changes, |c| reactions(c).is_some_and(|r| r.is_empty())).await;
}

/// A refused Save is named as one, unlike other preferences, and the
/// message is not left looking saved.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_save_is_undone_and_named() {
    let server = server().await;
    on(&server, "PUT", format!("users/{ME}/preferences"))
        .answer(refused(
            403,
            "api.context.permissions.app_error",
            "No permission.",
        ))
        .await;
    let (sync, changes) = connected(&server).await;
    let saved = |change: &ChangeSet, held: bool| matches!(change, ChangeSet::Saved(ids) if ids.contains(&"p1".to_owned()) == held);
    sync.send(Command::SetSaved {
        post_id: "p1".into(),
        saved: true,
    });
    next(&changes, |c| saved(c, true)).await;
    let mut refused = None;
    let mut undone = false;
    // Both come with the refusal, in either order.
    while refused.is_none() || !undone {
        match next(&changes, |c| {
            matches!(c, ChangeSet::Failed(_)) || saved(c, false)
        })
        .await
        {
            ChangeSet::Failed(error) => refused = Some(error),
            _ => undone = true,
        }
    }
    assert_eq!(
        refused,
        Some(CommandError::Server {
            action: "save message",
            target: "p1".into(),
            error: "You don't have permission to do that.".into(),
        })
    );
}

/// The server's answer to a post's edit, slow for one text: what a busy
/// server does with the first of two quick edits. It notes when each
/// edit arrived.
struct SlowEdit {
    slow: &'static str,
    arrived: std::sync::Arc<std::sync::Mutex<Vec<(String, std::time::Instant)>>>,
}

impl wiremock::Respond for SlowEdit {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let body: serde_json::Value = serde_json::from_slice(&request.body).unwrap();
        let message = body["message"].as_str().unwrap_or_default().to_owned();
        self.arrived
            .lock()
            .unwrap()
            .push((message.clone(), std::time::Instant::now()));
        let delay = if message == self.slow {
            SLOW
        } else {
            std::time::Duration::ZERO
        };
        ok(json!({
            "id": "p1", "channel_id": "c1", "user_id": ME, "create_at": 100,
            "update_at": 200, "edit_at": 200, "message": message
        }))
        .set_delay(delay)
    }
}

const SLOW: std::time::Duration = std::time::Duration::from_millis(300);

/// An edit and its Undo, sent one right after the other, reach the server
/// in that order even when the edit's request is slow: the Undo waits for
/// it, so the edit can't land last and put back what Undo took away.
#[tokio::test(flavor = "multi_thread")]
async fn a_posts_edits_reach_the_server_in_the_order_they_were_made() {
    let server = server().await;
    let arrived = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    request("PUT", "posts/p1/patch")
        .respond_with(SlowEdit {
            slow: "B",
            arrived: arrived.clone(),
        })
        .expect(2)
        .mount(&server)
        .await;
    let (sync, _changes) = connected(&server).await;
    // A to B, then Undo puts A back at once.
    for message in ["B", "A"] {
        sync.send(Command::EditPost {
            post_id: "p1".into(),
            message: message.into(),
            file_ids: None,
        });
    }
    // The slow edit arrives, then the Undo after it.
    assert!(until(async || arrived.lock().unwrap().len() == 2).await);
    let arrived = arrived.lock().unwrap().clone();
    let order: Vec<&str> = arrived
        .iter()
        .map(|(message, _)| message.as_str())
        .collect();
    assert_eq!(order, ["B", "A"]);
    // Undo left only once the slow edit was answered.
    assert!(
        arrived[1].1.duration_since(arrived[0].1) >= SLOW,
        "Undo went {:?} after the edit, before its answer",
        arrived[1].1.duration_since(arrived[0].1)
    );
}

/// Notes when each write arrived, and answers it late.
struct SlowWrites(std::sync::Arc<std::sync::Mutex<Vec<std::time::Instant>>>);

impl wiremock::Respond for SlowWrites {
    fn respond(&self, _: &wiremock::Request) -> ResponseTemplate {
        self.0.lock().unwrap().push(std::time::Instant::now());
        ok(json!({"status": "OK"})).set_delay(SLOW)
    }
}

/// Two quick taps that undo each other reach the server in the order they were
/// made, or the first one would be what stays.
#[tokio::test(flavor = "multi_thread")]
async fn what_changes_the_same_thing_reaches_the_server_in_order() {
    let save = |saved| Command::SetSaved {
        post_id: "p1".into(),
        saved,
    };
    let pin = |pinned| {
        Command::Request(Request::SetPinned {
            post_id: "p1".into(),
            pinned,
        })
    };
    let status = |status| Command::Request(Request::SetCustomStatus { status });
    let away = CustomStatus {
        text: "Away".into(),
        ..CustomStatus::default()
    };
    for (what, commands) in [
        ("save", [save(true), save(false)]),
        ("pin", [pin(true), pin(false)]),
        ("status", [status(Some(away)), status(None)]),
    ] {
        let server = server().await;
        let arrived = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        for verb in ["PUT", "POST", "DELETE"] {
            wiremock::Mock::given(wiremock::matchers::method(verb))
                .and(wiremock::matchers::path_regex(
                    "preferences(/delete)?$|/(un)?pin$|status/custom$",
                ))
                .respond_with(SlowWrites(arrived.clone()))
                .with_priority(1)
                .mount(&server)
                .await;
        }
        let (sync, _changes) = connected(&server).await;
        for command in commands {
            sync.send(command);
        }
        assert!(
            until(async || arrived.lock().unwrap().len() == 2).await,
            "{what}"
        );
        let arrived = arrived.lock().unwrap().clone();
        let apart = arrived[1].duration_since(arrived[0]);
        assert!(apart >= SLOW, "{what}: {apart:?} apart");
    }
}

/// A channel whose posts the server didn't give says so; opening it again
/// asks again, and a load that works takes it back.
#[tokio::test(flavor = "multi_thread")]
async fn a_channel_that_failed_to_load_can_be_asked_for_again() {
    let server = server().await;
    let posts = format!("/api/v4/users/{ME}/channels/c2/posts/unread");
    request("GET", posts)
        .respond_with(ResponseTemplate::new(501))
        .with_priority(1)
        .up_to_n_times(1)
        .mount(&server)
        .await;
    get(
        &format!("users/{ME}/channels/c2/posts/unread"),
        json!({"order": [], "posts": {}}),
    )
    .with_priority(2)
    .mount(&server)
    .await;
    let (sync, changes) = connected(&server).await;
    let open = || {
        sync.send(Command::OpenChannel {
            channel_id: "c2".into(),
        })
    };
    open();
    wait_for!(
        changes, ChangeSet::Connection(Connection::ChannelFailed { channel_id, .. })
            if channel_id == "c2"
    );
    open();
    wait_for!(
        changes, ChangeSet::Connection(Connection::ChannelLoaded { channel_id })
            if channel_id == "c2"
    );
}
