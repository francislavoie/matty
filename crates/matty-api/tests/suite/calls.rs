//! The Calls plugin's REST API. The bodies are what Calls 1.9.2 answered on
//! the development server.

use crate::common::on;
use matty_api::Client;
use serde_json::json;
use wiremock::{MockServer, ResponseTemplate};

const CALLS: &str = "/plugins/com.mattermost.calls";

async fn answer(server: &MockServer, at: &str, body: serde_json::Value) {
    on(server, "GET", format!("{CALLS}/{at}"))
        .answer(body)
        .await;
}

#[tokio::test]
async fn the_version_config_and_calls_decode() {
    let server = MockServer::start().await;
    answer(
        &server,
        "version",
        json!({"version": "1.9.2", "build": "7f52e86b"}),
    )
    .await;
    answer(
        &server,
        "config",
        json!({
            "ICEHostOverride": "192.0.2.1", "UDPServerPort": 8443, "EnableRinging": true,
            "ICEServers": null, "ICEServersConfigs": [
                {"urls": ["stun:stun.example.com:3478"]},
                {"urls": ["turn:turn.example.com"], "username": "u", "credential": "p"}
            ],
            "DefaultEnabled": true, "MaxCallParticipants": 0, "NeedsTURNCredentials": true,
            "GroupCallsAllowed": false, "EnableDCSignaling": false, "sku_short_name": "starter"
        }),
    )
    .await;
    answer(
        &server,
        "turn-credentials",
        json!([{"urls": ["turn:turn.example.com"], "username": "1:u", "credential": "c"}]),
    )
    .await;
    answer(
        &server,
        "channels?mobilev2=true",
        json!([
            {"channel_id": "c1", "call": {
                "id": "call1", "start_at": 1797893711899_i64, "thread_id": "p1", "post_id": "p1",
                "sessions": [{"session_id": "s1", "user_id": "u2", "unmuted": false, "raised_hand": 0}],
                "screen_sharing_session_id": "", "owner_id": "u2", "host_id": "u2",
                "dismissed_notification": {"u3": true}}},
            {"channel_id": "c2", "enabled": false}
        ]),
    )
    .await;
    let client = Client::new(server.uri()).unwrap().with_token("token");

    assert!(!client.calls_version().await.unwrap().uses_livekit());
    let config = client.calls_config().await.unwrap();
    assert!(config.enable_ringing && config.default_enabled && config.needs_turn_credentials);
    assert!(!config.group_calls_allowed);
    assert_eq!(config.ice_servers.len(), 2);
    assert_eq!(config.ice_servers[1].credential, "p");
    assert_eq!(client.calls_turn_credentials().await.unwrap().len(), 1);

    let channels = client.calls_channels().await.unwrap();
    let call = channels[0].call.as_ref().unwrap();
    assert_eq!(call.sessions[0].user_id, "u2");
    assert_eq!(call.dismissed_notification.get("u3"), Some(&true));
    assert_eq!(channels[1].enabled, Some(false));
    assert!(channels[1].call.is_none());
}

#[tokio::test]
async fn ignoring_a_call_tells_the_server_and_no_plugin_is_not_found() {
    let server = MockServer::start().await;
    let ignored = format!("{CALLS}/calls/c1/dismiss-notification");
    on(&server, "POST", ignored)
        .once(ResponseTemplate::new(200))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("token");
    client.calls_dismiss("c1").await.unwrap();
    assert!(client.calls_version().await.unwrap_err().is_not_found());
}
