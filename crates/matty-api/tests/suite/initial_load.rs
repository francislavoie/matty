//! Initial-load models decode the responses recorded from Mattermost 10.5
//! (`scripts/record-fixtures.py` against the seeded dev server), and the paged and conditional helpers work.

use std::time::Duration;

use crate::common::{fixture, ok, on};
use matty_api::{
    Client, Fetched, ServerCapabilities,
    capabilities::OldFormat,
    models::{
        Channel, ChannelMember, ChannelStats, Emoji, Preference, SidebarCategories, Status, Team,
        TeamMember, User,
    },
};
use serde_json::{Value, json};
use wiremock::matchers::{header, query_param};
use wiremock::{MockServer, ResponseTemplate};

#[test]
fn recorded_responses_decode() {
    let me: User = fixture("users_me");
    assert_eq!(me.username, "tester");
    let teams: Vec<Team> = fixture("my_teams");
    assert_eq!(teams[0].name, "dev");
    let members: Vec<TeamMember> = fixture("my_team_members");
    assert_eq!(members[0].user_id, me.id);
    let channels: Vec<Channel> = fixture("my_channels");
    assert!(channels.iter().any(|c| c.name == "design" && c.kind == "O"));
    let categories: SidebarCategories = fixture("sidebar_categories");
    let kinds: Vec<&str> = categories
        .categories
        .iter()
        .map(|c| c.kind.as_str())
        .collect();
    assert!(kinds.contains(&"favorites") && kinds.contains(&"channels"));
    assert_eq!(categories.order.len(), categories.categories.len());
    let emoji: Vec<Emoji> = fixture("emoji_page");
    assert_eq!(emoji[0].name, "matty");
    let users: Vec<User> = fixture("users_page");
    assert!(users.iter().any(|u| u.username == "ada.lovelace"));
    let by_id: Vec<User> = fixture("users_by_ids");
    assert_eq!(by_id[0].id, me.id);
    let statuses: Vec<Status> = fixture("statuses");
    assert_eq!(statuses[0].user_id, me.id);
    let stats: ChannelStats = fixture("channel_stats");
    assert!(stats.member_count >= 1);
}

#[test]
fn channel_members_decode_root_and_non_root_counts() {
    let members: Vec<ChannelMember> = fixture("my_channel_members");
    assert!(!members.is_empty());
    assert!(!members.iter().any(ChannelMember::is_muted));
    let muted: ChannelMember = serde_json::from_value(
        json!({"channel_id": "c", "notify_props": {"mark_unread": "mention"}}),
    )
    .unwrap();
    assert!(muted.is_muted());
    assert_eq!(muted.msg_count_root, 0, "missing fields default");
}

#[test]
fn the_recorded_server_config_gives_capabilities() {
    let config: OldFormat = fixture("config_client");
    let license: OldFormat = fixture("license_client");
    let caps = ServerCapabilities::from_old_format(&config, &license).unwrap();
    assert_eq!((caps.version.major, caps.version.minor), (10, 5));
    assert!(!caps.licensed);
    assert!(caps.minimum_supported().is_ok());
}

fn emoji(n: usize) -> Vec<Value> {
    (0..n)
        .map(|i| json!({"id": format!("e{i}"), "name": format!("e{i}")}))
        .collect()
}

#[tokio::test]
async fn emoji_pages_until_a_short_page() {
    let server = MockServer::start().await;
    for (page, count) in [("0", 200), ("1", 200), ("2", 3)] {
        on(&server, "GET", "emoji")
            .and(query_param("page", page))
            .and(query_param("per_page", "200"))
            .once(ok(emoji(count)))
            .await;
    }
    let all = Client::new(server.uri())
        .unwrap()
        .all_emoji()
        .await
        .unwrap();
    assert_eq!(all.len(), 403);
}

/// Pages past the end are asked for with the last one, and may fail.
#[tokio::test]
async fn emoji_pages_asked_for_together_keep_their_order() {
    let server = MockServer::start().await;
    for (page, count) in [(0, 200), (1, 200), (2, 200), (3, 7)] {
        let items: Vec<Value> = (0..count)
            .map(|i| json!({"id": format!("p{page}-{i}"), "name": "e"}))
            .collect();
        // The first of a group answers last.
        let answer = ok(items).set_delay(Duration::from_millis(60 * (page % 2)));
        on(&server, "GET", "emoji")
            .and(query_param("page", page.to_string()))
            .once(answer)
            .await;
    }
    let all = Client::new(server.uri())
        .unwrap()
        .all_emoji()
        .await
        .unwrap();
    let expected = [(0, 200), (1, 200), (2, 200), (3, 7)];
    let expected = expected
        .iter()
        .flat_map(|(page, count)| (0..*count).map(move |i| format!("p{page}-{i}")));
    assert!(all.iter().map(|one| one.id.clone()).eq(expected));
}

#[tokio::test]
async fn emoji_stop_at_an_empty_page() {
    let server = MockServer::start().await;
    on(&server, "GET", "emoji?page=0")
        .answer(ok(emoji(200)))
        .await;
    on(&server, "GET", "emoji?page=1").once(ok(emoji(0))).await;
    let all = Client::new(server.uri())
        .unwrap()
        .all_emoji()
        .await
        .unwrap();
    assert_eq!(all.len(), 200);
}

#[tokio::test]
async fn avatar_is_not_modified_when_the_etag_matches() {
    let server = MockServer::start().await;
    on(&server, "GET", "users/u1/image")
        .and(header("if-none-match", "\"v1\""))
        .answer(ResponseTemplate::new(304))
        .await;
    on(&server, "GET", "users/u1/image")
        .answer(
            ResponseTemplate::new(200)
                .insert_header("ETag", "\"v1\"")
                .insert_header("Content-Type", "image/png")
                .set_body_bytes(vec![0x89, b'P', b'N', b'G']),
        )
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let Fetched::Fresh {
        bytes,
        etag,
        content_type,
    } = client.avatar("u1", None).await.unwrap()
    else {
        panic!("expected the image");
    };
    assert_eq!(bytes, vec![0x89, b'P', b'N', b'G']);
    assert_eq!(content_type.as_deref(), Some("image/png"));
    let etag = etag.unwrap();
    assert_eq!(
        client.avatar("u1", Some(&etag)).await.unwrap(),
        Fetched::NotModified
    );
}

#[tokio::test]
async fn patch_notify_props_sends_the_whole_map() {
    use wiremock::matchers::body_json;
    let server = MockServer::start().await;
    let props = json!({"desktop": "mention", "mention_keys": "deploy,@arya"});
    on(&server, "PUT", "users/u1/patch")
        .and(body_json(json!({ "notify_props": props })))
        .answer(json!({"id": "u1", "username": "arya", "notify_props": props}))
        .await;
    let map: std::collections::HashMap<String, String> =
        serde_json::from_value(props.clone()).unwrap();
    let user = Client::new(server.uri())
        .unwrap()
        .patch_notify_props("u1", &map)
        .await
        .unwrap();
    assert_eq!(user.notify_props["mention_keys"], "deploy,@arya");
}

#[tokio::test]
async fn set_status_sends_the_dnd_end_time() {
    use wiremock::matchers::body_partial_json;
    let server = MockServer::start().await;
    on(&server, "PUT", "users/u1/status")
        .and(body_partial_json(
            json!({"user_id": "u1", "status": "dnd", "dnd_end_time": 1800000000}),
        ))
        .answer(json!({"user_id": "u1", "status": "dnd", "dnd_end_time": 1800000000}))
        .await;
    let status = Client::new(server.uri())
        .unwrap()
        .set_status("u1", "dnd", Some(1_800_000_000))
        .await
        .unwrap();
    assert_eq!(status.dnd_end_time, 1_800_000_000);
}

#[tokio::test]
async fn one_channel_and_my_membership() {
    let server = MockServer::start().await;
    let channels: Vec<Value> = fixture("my_channels");
    let members: Vec<Value> = fixture("my_channel_members");
    on(&server, "GET", "channels/c1")
        .once(ok(&channels[0]))
        .await;
    on(&server, "GET", "channels/c1/members/me")
        .once(ok(&members[0]))
        .await;
    let client = Client::new(server.uri()).unwrap();
    let channel = client.channel("c1").await.unwrap();
    assert_eq!(channel.id, channels[0]["id"].as_str().unwrap());
    let member = client.my_channel_member("c1").await.unwrap();
    assert_eq!(
        member.channel_id,
        members[0]["channel_id"].as_str().unwrap()
    );
}

#[tokio::test]
async fn a_channel_by_its_url_name() {
    let server = MockServer::start().await;
    let channels: Vec<Value> = fixture("my_channels");
    on(
        &server,
        "GET",
        "teams/t1/channels/name/town-square?include_deleted=true",
    )
    .once(ok(&channels[0]))
    .await;
    let client = Client::new(server.uri()).unwrap();
    // Anything but a channel name's characters is dropped from the path.
    let channel = client
        .channel_by_name("t1", "town-square/?#")
        .await
        .unwrap();
    assert_eq!(channel.id, channels[0]["id"].as_str().unwrap());
}

#[tokio::test]
async fn custom_status_is_set_cleared_and_read_from_props() {
    use matty_api::models::CustomStatus;
    use wiremock::matchers::body_json;
    let server = MockServer::start().await;
    let status = CustomStatus {
        emoji: "calendar".into(),
        text: "In a meeting".into(),
        duration: "one_hour".into(),
        expires_at: "2026-11-05T10:00:00Z".into(),
    };
    on(&server, "PUT", "users/u1/status/custom")
        .and(body_json(json!({
            "emoji": "calendar", "text": "In a meeting",
            "duration": "one_hour", "expires_at": "2026-11-05T10:00:00Z"
        })))
        .once(json!({"status": "OK"}))
        .await;
    on(&server, "DELETE", "users/u1/status/custom")
        .once(json!({"status": "OK"}))
        .await;
    let client = Client::new(server.uri()).unwrap();
    client.set_custom_status("u1", &status).await.unwrap();
    client.clear_custom_status("u1").await.unwrap();

    // The server keeps the status as a JSON string in `props`, and the
    // recent ones as one in a preference.
    let user: User = serde_json::from_value(json!({
        "id": "u1",
        "props": {
            "customStatus": serde_json::to_string(&status).unwrap()
        }
    }))
    .unwrap();
    assert_eq!(user.custom_status(), Some(status));
    let recent: Preference = serde_json::from_value(json!({
        "category": "custom_status",
        "name": "recent_custom_statuses",
        "value": "[{\"emoji\":\"palm_tree\",\"text\":\"On a vacation\",\"duration\":\"this_week\"}]"
    }))
    .unwrap();
    assert_eq!(CustomStatus::recent(&[recent])[0].emoji, "palm_tree");
    assert!(CustomStatus::recent(&[]).is_empty());
    // Cleared statuses, missing ones and `null` props read as none.
    let cleared: User =
        serde_json::from_value(json!({"id": "u1", "props": {"customStatus": ""}})).unwrap();
    assert_eq!(cleared.custom_status(), None);
    let bare: User = serde_json::from_value(json!({"id": "u1", "props": null})).unwrap();
    assert_eq!(bare.custom_status(), None);
}
