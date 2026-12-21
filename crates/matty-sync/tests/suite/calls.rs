//! A server's calls reach the app, once it asks to follow them.

use crate::common::{self, asked, next, on, requested, server_licensed, until};
use std::sync::Arc;

use matty_api::ws::WsEvent;
use matty_sync::{CallsCommand, ChangeSet, Command, Request, ServerCalls};
use serde_json::json;
use wiremock::ResponseTemplate;

const PLUGIN: &str = "/plugins/com.mattermost.calls";

fn calls(change: &ChangeSet) -> Option<&Arc<ServerCalls>> {
    match change {
        ChangeSet::Calls(calls) => Some(calls),
        _ => None,
    }
}

async fn with_calls() -> wiremock::MockServer {
    let server = server_licensed(json!({})).await;
    for (route, body) in [
        ("version", json!({"version": "1.9.2"})),
        (
            "config",
            json!({"DefaultEnabled": true, "EnableRinging": true}),
        ),
        (
            "channels",
            json!([{"channel_id": "c1", "enabled": true, "call": {
                "id": "call1", "start_at": 5, "owner_id": "u2", "host_id": "u2",
                "sessions": [{"session_id": "s2", "user_id": "u2"}]
            }}]),
        ),
    ] {
        on(&server, "GET", format!("{PLUGIN}/{route}"))
            .answer(body)
            .await;
    }
    server
}

#[tokio::test(flavor = "multi_thread")]
async fn a_followed_server_tells_its_calls_and_dismisses() {
    let server = with_calls().await;
    let ignored = format!("{PLUGIN}/calls/c1/dismiss-notification");
    on(&server, "POST", &ignored)
        .once(ResponseTemplate::new(200))
        .await;
    let (sync, changes) = common::connected(&server).await;
    sync.send(Command::Calls(CallsCommand::Follow));
    let change = next(&changes, |change| {
        calls(change).is_some_and(|calls| calls.call("c1").is_some())
    })
    .await;
    let known = calls(&change).unwrap();
    assert_eq!(known.call("c1").unwrap().sessions.len(), 1);
    assert!(known.can_start("c2", "D", false));

    // The app joins with the engine's own session.
    let (answer, client) = async_channel::bounded(1);
    sync.send(Command::Calls(CallsCommand::Client(answer)));
    assert!(client.recv().await.unwrap().calls_channels().await.is_ok());

    sync.send(Request::IgnoreCall {
        channel_id: "c1".into(),
    });
    assert!(until(async || asked(&server, &ignored).await).await);
    // The last one leaves: it is over.
    sync.send(Command::Event(Box::new(WsEvent::Calls(
        matty_api::models::CallEvent::Ended {
            channel_id: "c1".into(),
        },
    ))));
    next(&changes, |change| {
        calls(change).is_some_and(|calls| calls.call("c1").is_none())
    })
    .await;
    server.verify().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_app_that_does_not_ask_costs_the_server_nothing() {
    let server = with_calls().await;
    let (sync, changes) = common::connected(&server).await;
    sync.send(Command::OpenChannel {
        channel_id: "c1".into(),
    });
    next(&changes, |change| matches!(change, ChangeSet::Posts { .. })).await;
    let asked = requested(&server).await;
    assert!(!asked.iter().any(|path| path.contains("mattermost.calls")));
}
