//! Browse channels, find people and create a channel (PLAN §3 M1).

use crate::common::{ME, connected, made, next, on, server, wait_for};
use matty_sync::{ChangeSet, Command, Request};
use serde_json::json;
use wiremock::matchers::body_json;

#[tokio::test(flavor = "multi_thread")]
async fn browse_people_and_create_answer_with_their_change_sets() {
    let server = server().await;
    on(&server, "GET", "teams/t1/channels?page=0").once(json!([
            {"id": "c1", "team_id": "t1", "type": "O", "name": "c1", "display_name": "C1"},
            {"id": "c2", "team_id": "t1", "type": "O", "name": "design", "display_name": "Design", "purpose": "Pixels"}
        ])).await;
    on(&server, "POST", "channels/stats/member_count")
        .and(body_json(json!(["c1", "c2"])))
        .answer(json!({"c1": 4, "c2": 9}))
        .await;
    // New message lists the whole server: by default anyone may message
    // anyone (`RestrictDirectMessage` = `any`).
    on(&server, "GET", "users?active=true")
        .and(wiremock::matchers::query_param_is_missing("in_team"))
        .answer(json!([
            {"id": "ada", "username": "ada", "first_name": "Ada"}
        ]))
        .await;
    on(&server, "POST", "channels")
        .and(body_json(json!({
            "team_id": "t1", "name": "ship-it", "display_name": "Ship it",
            "purpose": "", "type": "O"
        })))
        .answer(made(json!({
            "id": "c9", "team_id": "t1", "type": "O", "name": "ship-it", "display_name": "Ship it"
        })))
        .await;
    on(&server, "GET", format!("channels/c9/members/{ME}"))
        .answer(json!({
            "channel_id": "c9", "user_id": ME, "notify_props": {"mark_unread": "all"}
        }))
        .await;

    let (sync, changes) = connected(&server).await;

    sync.send(Command::Browse {
        team_id: "t1".into(),
    });
    let (channels, members) = wait_for!(
        changes, ChangeSet::Directory { channels, members, .. } => (channels, members)
    );
    assert_eq!(channels.len(), 2);
    assert_eq!(members["c2"], 9);

    sync.send(Command::FindPeople {
        team_id: "t1".into(),
    });
    let users = wait_for!(changes, ChangeSet::People { users, .. } => users);
    assert_eq!(users[0].first_name, "Ada");

    sync.send(Request::CreateChannel {
        team_id: "t1".into(),
        name: "ship-it".into(),
        display_name: "Ship it".into(),
        purpose: String::new(),
        private: false,
    });
    let channel_id = wait_for!(changes, ChangeSet::ChannelReady { channel_id, .. } => channel_id);
    assert_eq!(channel_id, "c9");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_search_answers_with_its_posts_and_then_authors_not_in_the_cache() {
    let server = server().await;
    on(&server, "POST", "teams/t1/posts/search").and(wiremock::matchers::body_partial_json(json!({"terms": "lunch from:ada", "time_zone_offset": 3600}))).once(json!({
            "order": ["p2", "p1"],
            "posts": {
                "p1": {"id": "p1", "channel_id": "c1", "user_id": "ada", "create_at": 1, "message": "lunch?"},
                "p2": {"id": "p2", "channel_id": "c1", "user_id": "ada", "create_at": 2, "message": "lunch!"}
            },
            "matches": {"p1": ["lunch"], "p2": ["lunch"]}
        })).await;
    on(&server, "POST", "users/ids")
        .answer(json!([
            {"id": "ada", "username": "ada", "first_name": "Ada"}
        ]))
        .await;

    let (sync, changes) = connected(&server).await;
    sync.send(Command::Search {
        id: 1,
        team_id: "t1".into(),
        terms: "lunch from:ada".into(),
        time_zone_offset: 3600,
        page: 0,
        all_teams: false,
        cached_first: true,
    });
    let (terms, posts) = wait_for!(
        changes, ChangeSet::Search { terms, posts, .. } => (terms, posts)
    );
    assert_eq!(terms, "lunch from:ada");
    assert_eq!(
        posts.iter().map(|p| p.id.as_str()).collect::<Vec<_>>(),
        ["p2", "p1"]
    );
    let users = wait_for!(changes, ChangeSet::Users(users) => users);
    assert_eq!(users[0].id, "ada");
}

/// `from:` with a first name asks the server for that person's username,
/// which comes from the people already cached.
#[tokio::test(flavor = "multi_thread")]
async fn a_search_from_a_first_name_asks_for_the_username() {
    let server = server().await;
    on(&server, "GET", "users?active=true")
        .answer(json!([
            {"id": "ada", "username": "ada.lovelace", "first_name": "Ada"}
        ]))
        .await;
    on(&server, "POST", "teams/t1/posts/search").and(wiremock::matchers::body_partial_json(json!({"terms": "lunch from:ada.lovelace"}))).once(json!({
            "order": ["p1"],
            "posts": {
                "p1": {"id": "p1", "channel_id": "c1", "user_id": "ada", "create_at": 1, "message": "lunch?"}
            }
        })).await;

    let (sync, changes) = connected(&server).await;
    sync.send(Command::FindPeople {
        team_id: "t1".into(),
    });
    wait_for!(changes, ChangeSet::People { users, .. } => users);
    sync.send(Command::Search {
        id: 1,
        team_id: "t1".into(),
        terms: "lunch from:Ada".into(),
        time_zone_offset: 0,
        page: 0,
        all_teams: false,
        cached_first: true,
    });
    let posts = wait_for!(changes, ChangeSet::Search { posts, .. } => posts);
    assert_eq!(posts[0].id, "p1");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_all_teams_search_asks_the_whole_server() {
    let server = server().await;
    on(&server, "POST", "posts/search").and(wiremock::matchers::body_partial_json(json!({"terms": "lunch"}))).once(json!({
            "order": ["p1"],
            "posts": {
                "p1": {"id": "p1", "channel_id": "c9", "user_id": "ada", "create_at": 1, "message": "lunch?"}
            }
        })).await;
    on(&server, "POST", "files/search")
        .once(json!({"order": [], "file_infos": {}}))
        .await;

    let (sync, changes) = connected(&server).await;
    sync.send(Command::Search {
        id: 1,
        team_id: "t1".into(),
        terms: "lunch".into(),
        time_zone_offset: 0,
        page: 0,
        all_teams: true,
        cached_first: true,
    });
    let posts = wait_for!(changes, ChangeSet::Search { posts, .. } => posts);
    assert_eq!(posts[0].id, "p1");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_search_that_fails_says_which_it_was() {
    let server = server().await;
    on(&server, "POST", "posts/search")
        .answer(wiremock::ResponseTemplate::new(400))
        .await;

    let (sync, changes) = connected(&server).await;
    sync.send(Command::Search {
        id: 2,
        team_id: "t1".into(),
        terms: "lunch".into(),
        time_zone_offset: 0,
        page: 2,
        all_teams: true,
        cached_first: false,
    });
    let failed = wait_for!(
        changes, ChangeSet::SearchFailed { id, .. } => id
    );
    assert_eq!(failed, 2);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_channel_lists_its_members_and_admins_and_changes_an_admin() {
    let server = server().await;
    on(&server, "GET", "users?in_channel=c1&sort=admin")
        .answer(json!([
            {"id": "ada", "username": "ada", "first_name": "Ada"},
            {"id": "bob", "username": "bob", "first_name": "Bob"}
        ]))
        .await;
    on(&server, "GET", "channels/c1/members")
        .answer(json!([
            {"channel_id": "c1", "user_id": "ada", "roles": "channel_user channel_admin"},
            {"channel_id": "c1", "user_id": "bob", "roles": "channel_user", "scheme_admin": false},
            {"channel_id": "c1", "user_id": "cy", "roles": "channel_user", "scheme_admin": true}
        ]))
        .await;
    on(&server, "PUT", "channels/c1/members/bob/schemeRoles")
        .and(body_json(
            json!({"scheme_admin": true, "scheme_user": true}),
        ))
        .once(json!({"status": "OK"}))
        .await;

    let (sync, changes) = connected(&server).await;

    sync.send(Request::ChannelMembers {
        channel_id: "c1".into(),
    });
    let (users, admins) = wait_for!(
        changes, ChangeSet::ChannelMembers { users, admins, .. } => (users, admins)
    );
    assert_eq!(users.len(), 2);
    assert_eq!(&*admins, ["ada".to_owned(), "cy".to_owned()]);

    sync.send(Request::SetChannelAdmin {
        channel_id: "c1".into(),
        user_id: "bob".into(),
        admin: true,
    });
    next(&changes, |c| matches!(c, ChangeSet::ChannelMembers { .. })).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn channel_files_search_the_channel_newest_first() {
    let server = server().await;
    on(&server, "POST", "teams/t1/files/search").and(wiremock::matchers::body_partial_json(json!({"terms": "channel:c1"}))).once(json!({
            "order": ["f1", "f2", "f3"],
            "file_infos": {
                "f1": {"id": "f1", "channel_id": "c1", "user_id": "ada", "name": "old.png", "create_at": 1},
                "f2": {"id": "f2", "channel_id": "c1", "user_id": "ada", "name": "new.pdf", "create_at": 3},
                "f3": {"id": "f3", "channel_id": "c1", "user_id": "ada", "name": "gone.txt", "create_at": 2, "delete_at": 5}
            }
        })).await;

    let (sync, changes) = connected(&server).await;

    sync.send(Request::ChannelFiles {
        team_id: "t1".into(),
        channel_id: "c1".into(),
    });
    let (channel_id, files) = wait_for!(
        changes, ChangeSet::ChannelFiles { channel_id, files } => (channel_id, files)
    );
    assert_eq!(channel_id, "c1");
    let names: Vec<_> = files.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, ["new.pdf", "old.png"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn add_members_offers_the_team_people_not_in_the_channel() {
    let server = server().await;
    on(&server, "GET", "users?in_team=t1&not_in_channel=c1")
        .once(json!([
            {"id": "bo", "username": "bo", "first_name": "Bo"}
        ]))
        .await;

    let (sync, changes) = connected(&server).await;

    sync.send(Request::NonMembers {
        team_id: "t1".into(),
        channel_id: "c1".into(),
        group_constrained: false,
    });
    let (channel_id, users) = wait_for!(
        changes, ChangeSet::NonMembers { channel_id, users } => (channel_id, users)
    );
    assert_eq!(channel_id, "c1");
    assert_eq!(users[0].first_name, "Bo");
}

#[tokio::test(flavor = "multi_thread")]
async fn browse_lists_archived_channels_without_counting_their_members() {
    let server = server().await;
    on(&server, "GET", "teams/t1/channels")
        .answer(json!([
            {"id": "c1", "team_id": "t1", "type": "O", "name": "c1", "display_name": "C1"}
        ]))
        .await;
    on(&server, "GET", "teams/t1/channels/deleted").answer(json!([
            {"id": "old", "team_id": "t1", "type": "O", "name": "old", "display_name": "Old", "delete_at": 5}
        ])).await;
    // The server refuses a count that names an archived channel the user
    // isn't in, so asking for one emptied Browse.
    on(&server, "POST", "channels/stats/member_count")
        .and(body_json(json!(["c1"])))
        .answer(json!({"c1": 4}))
        .await;

    let (sync, changes) = connected(&server).await;

    sync.send(Command::Browse {
        team_id: "t1".into(),
    });
    let (channels, members) = wait_for!(
        changes, ChangeSet::Directory { channels, members, .. } => (channels, members)
    );
    assert_eq!(channels.len(), 2);
    assert_eq!(members["c1"], 4);
}
