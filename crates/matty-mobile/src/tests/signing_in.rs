//! Signing in, against a mock server with one team and one channel, and
//! against a real one where CI has it (docs/dev-server.md).

#[path = "../../../matty-api/tests/common/mod.rs"]
mod api;

use std::path::Path;
use std::sync::{MutexGuard, PoisonError, mpsc};
use std::time::Duration;

use api::{on, recorded, refused};
use serde_json::{Value, json};
use wiremock::{MockServer, Request, ResponseTemplate};

use super::{ME, TURN, first, messages, send};
use crate::api::account::{self, ServerAnswer, ServerInfo, SignInAnswer};
use crate::api::attachments::{Admitted, NewFile, admit_files};
use crate::api::rows::{
    ChannelRow, ClearAfter, CoreEvent, Me, PostRow, Presence, Profile, Transfer,
};
use crate::api::{actions, you};
use crate::{session, watch};

fn turn() -> MutexGuard<'static, ()> {
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Takes `ada` with the password `right` and, after it, the code `123456`.
async fn server() -> MockServer {
    let server = MockServer::start().await;
    let me = json!({"id": "me", "username": "ada", "first_name": "Ada", "last_name": "Lovelace"});
    let mut config = recorded("config_client");
    config["MaxFileSize"] = json!("10");
    for (route, answer) in [
        ("system/ping", json!({"status": "OK"})),
        ("config/client", config),
        ("license/client", recorded("license_client")),
        ("users/me", me.clone()),
        ("users/me/preferences", json!([])),
        (
            "users/me/teams",
            json!([{"id": "t1", "name": "one", "display_name": "One", "type": "O"}]),
        ),
        (
            "users/me/teams/t1/channels",
            json!([{"id": "c1", "team_id": "t1", "type": "O", "name": "c1", "display_name": "C1"}]),
        ),
        (
            "users/me/teams/t1/channels/members",
            json!([{"channel_id": "c1", "user_id": "me", "notify_props": {"mark_unread": "all"}}]),
        ),
        (
            "users/me/teams/t1/channels/categories",
            json!({"categories": [{"id": "cat", "team_id": "t1", "type": "channels",
                "display_name": "Channels", "channel_ids": ["c1"]}], "order": ["cat"]}),
        ),
        ("emoji", json!([])),
    ] {
        on(&server, "GET", route).answer(answer).await;
    }
    on(&server, "POST", "users/logout")
        .answer(json!({"status": "OK"}))
        .await;
    on(&server, "POST", "users/login")
        .answer(move |request: &Request| {
            let sent: Value = request.body_json().unwrap();
            if sent["password"] != "right" {
                let id = "api.user.login.invalid_credentials_email_username";
                return refused(401, id, "Enter a valid email or username and/or password.");
            }
            match sent["token"].as_str() {
                Some("123456") => ResponseTemplate::new(200)
                    .insert_header("Token", "secret")
                    .set_body_json(me.clone()),
                _ => refused(401, matty_api::MFA_REQUIRED_ID, "Invalid MFA token."),
            }
        })
        .await;
    server
}

async fn found(address: String) -> ServerInfo {
    match account::check_server(address, String::new()).await {
        ServerAnswer::Found { server } => server,
        other => panic!("{other:?}"),
    }
}

async fn sign_in(server: &ServerInfo, login: &str, password: &str, code: &str) -> SignInAnswer {
    account::sign_in(
        server.clone(),
        false,
        login.into(),
        password.into(),
        code.into(),
    )
    .await
}

fn open(account: &str, folder: &Path) -> mpsc::Receiver<CoreEvent> {
    let (sender, events) = mpsc::channel();
    let files = folder.join("files");
    let cache = folder.join("cache");
    session::open_account(
        session::next_opening(),
        account,
        String::new(),
        files.to_str().unwrap(),
        cache.to_str().unwrap(),
        move |event| sender.send(event).is_ok(),
    )
    .unwrap();
    events
}

fn home(events: &mpsc::Receiver<CoreEvent>) -> (Me, Vec<ChannelRow>) {
    let mut user = None;
    first(events, |event| match event {
        CoreEvent::Me { me, .. } => {
            user = Some(*me);
            None
        }
        CoreEvent::Home { sections, .. } if !sections.is_empty() => Some((
            user.take().expect("who the user is comes first"),
            sections.into_iter().flat_map(|s| s.channels).collect(),
        )),
        _ => None,
    })
}

#[track_caller]
fn post(events: &mpsc::Receiver<CoreEvent>, pick: impl Fn(&PostRow) -> bool) -> PostRow {
    first(events, |event| match event {
        CoreEvent::Channel { id, .. } => messages(&id).into_iter().find(&pick),
        _ => None,
    })
}

#[track_caller]
fn changed(events: &mpsc::Receiver<CoreEvent>, ready: impl Fn(&Me) -> bool) {
    // An earlier run on this server can have left it so.
    if ME.with_borrow(|me| me.as_ref().is_some_and(&ready)) {
        return;
    }
    first(events, |event| match event {
        CoreEvent::Me { me, .. } if ready(&me) => Some(()),
        _ => None,
    });
}

fn signed_out(events: &mpsc::Receiver<CoreEvent>) -> bool {
    first(events, |event| match event {
        CoreEvent::SignedOut { expired } => Some(expired),
        _ => None,
    })
}

fn databases(folder: &Path) -> usize {
    std::fs::read_dir(folder.join("files/accounts")).map_or(0, |files| files.count())
}

#[tokio::test(flavor = "multi_thread")]
#[expect(clippy::await_holding_lock, reason = "one workspace is open at a time")]
async fn an_account_opens_and_is_gone_after_signing_out() {
    let _turn = turn();
    let mock = server().await;
    let folder = tempfile::tempdir().unwrap();
    let server = found(mock.uri()).await;
    assert!(server.password);
    assert!(server.password && !server.ldap);

    let SignInAnswer::WrongPassword { message } = sign_in(&server, "ada", "wrong", "").await else {
        panic!("a wrong password was taken");
    };
    assert_eq!(message, "Wrong email, username or password.");
    let SignInAnswer::NeedsCode = sign_in(&server, "ada", "right", "").await else {
        panic!("the code was not asked for");
    };
    let SignInAnswer::Done { account } = sign_in(&server, " ada ", "right", "123456").await else {
        panic!("not signed in");
    };

    let events = open(&account, folder.path());
    let (me, channels) = home(&events);
    assert_eq!((me.id.as_str(), me.name.as_str()), ("me", "Ada Lovelace"));
    assert_eq!(channels[0].name, "C1");

    // It is not watched as well, even when that was asked for before.
    let (sender, watched) = mpsc::channel::<()>();
    let files = folder.path().join("files");
    let cache = folder.path().join("cache");
    let hold = move |_| sender.send(()).is_ok();
    watch::start(
        &account,
        files.to_str().unwrap(),
        cache.to_str().unwrap(),
        hold,
    )
    .unwrap();
    let over = std::iter::repeat_with(|| watched.recv_timeout(Duration::from_secs(5)))
        .find_map(Result::err);
    assert_eq!(over, Some(mpsc::RecvTimeoutError::Disconnected));

    // What it had shows again with no server at all.
    drop(mock);
    let events = open(&account, folder.path());
    assert_eq!(home(&events).1[0].name, "C1");
    assert!(databases(folder.path()) > 0);

    account::sign_out();
    assert!(!signed_out(&events));
    assert_eq!(databases(folder.path()), 0);
    // A screen that is still closing asks for nothing.
    crate::api::actions::close_channel("c1".into());
}

#[tokio::test(flavor = "multi_thread")]
#[expect(clippy::await_holding_lock, reason = "one workspace is open at a time")]
async fn a_file_over_the_servers_limit_is_not_taken() {
    let _turn = turn();
    let mock = server().await;
    let folder = tempfile::tempdir().unwrap();
    let server = found(mock.uri()).await;
    let SignInAnswer::Done { account } = sign_in(&server, "ada", "right", "123456").await else {
        panic!("not signed in");
    };
    let events = open(&account, folder.path());
    first(&events, |event| match event {
        CoreEvent::Connection { loaded: true, .. } => Some(()),
        _ => None,
    });

    let file = |size| NewFile {
        name: "video.mp4".into(),
        size,
    };
    let Admitted { taken, note } = admit_files(vec![file(11), file(10)], 0);
    assert_eq!(taken, [false, true]);
    assert!(note.unwrap().contains("video.mp4"));
}

/// The server has nowhere to put it, so it stays as the phone has it.
#[tokio::test(flavor = "multi_thread")]
#[expect(clippy::await_holding_lock, reason = "one workspace is open at a time")]
async fn a_message_that_is_not_sent_shows_its_files() {
    let _turn = turn();
    let mock = server().await;
    let folder = tempfile::tempdir().unwrap();
    let server = found(mock.uri()).await;
    let SignInAnswer::Done { account } = sign_in(&server, "ada", "right", "123456").await else {
        panic!("not signed in");
    };
    let events = open(&account, folder.path());
    home(&events);
    actions::open_channel("c1".into());
    let key = session::session().key();
    send(&key, "c1", "", "The plans", vec!["f1".into()]);
    let sent = post(&events, |post| post.source == "The plans");
    assert_eq!(sent.files.len(), 1);
}

#[tokio::test(flavor = "multi_thread")]
#[expect(clippy::await_holding_lock, reason = "one workspace is open at a time")]
async fn an_expired_session_keeps_what_the_phone_has() {
    let _turn = turn();
    let mock = server().await;
    let folder = tempfile::tempdir().unwrap();
    let server = found(mock.uri()).await;
    let SignInAnswer::Done { account } = sign_in(&server, "ada", "right", "123456").await else {
        panic!("not signed in");
    };
    on(&mock, "GET", "users/me")
        .instead(refused(401, "api.context.session_expired.app_error", ""))
        .await;
    let events = open(&account, folder.path());
    assert!(signed_out(&events));
    assert!(databases(folder.path()) > 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn what_is_not_a_mattermost_server_says_so() {
    let mock = MockServer::start().await;
    let host = mock.address().to_string();
    let ServerAnswer::Failed { message } = account::check_server(mock.uri(), String::new()).await
    else {
        panic!("found a server");
    };
    assert_eq!(
        message,
        format!("{host} answered, but it is not a Mattermost server. Check the address.")
    );
}

/// Against the seeded dev server: signs in, reads a channel, writes in it and
/// signs out.
#[tokio::test(flavor = "multi_thread")]
#[expect(clippy::await_holding_lock, reason = "one workspace is open at a time")]
async fn a_real_server_takes_a_message() {
    let Ok(url) = std::env::var("MATTY_TEST_SERVER") else {
        eprintln!("MATTY_TEST_SERVER not set; skipping");
        return;
    };
    // What the server refuses shows in the job's log.
    let _ = tracing_subscriber::fmt().with_test_writer().try_init();
    let password = std::env::var("MATTY_TEST_PASSWORD").unwrap();
    let _turn = turn();
    let folder = tempfile::tempdir().unwrap();
    let server = found(url).await;
    let SignInAnswer::WrongPassword { .. } = sign_in(&server, "tester", "wrong", "").await else {
        panic!("a wrong password was taken");
    };
    let SignInAnswer::Done { account } = sign_in(&server, "tester", &password, "").await else {
        panic!("not signed in");
    };
    let events = open(&account, folder.path());
    // Either can come first.
    let (mut connected, mut user, mut shown) = (false, None, None);
    let (me, channels) = first(&events, |event| {
        match event {
            CoreEvent::Connection { online, loaded, .. } => connected = online && loaded,
            CoreEvent::Me { me, .. } => user = Some(*me),
            CoreEvent::Home { sections, .. } if !sections.is_empty() => {
                let channels = sections.into_iter().flat_map(|s| s.channels);
                shown = Some((user.clone()?, channels.collect::<Vec<_>>()));
            }
            _ => {}
        }
        shown.take_if(|_| connected)
    });
    assert_eq!(me.username, "tester");
    let key = session::session().key();

    let channel = channels.iter().find(|c| c.name == "Town Square").unwrap();
    let text = format!(
        "Hello from the phone {}",
        jiff::Timestamp::now().as_millisecond()
    );
    actions::open_channel(channel.id.clone());
    send(&key, &channel.id, "", &text, Vec::new());
    let sent = post(&events, |post| post.source == text && !post.sending);
    assert!(sent.mine && sent.can_edit);
    let edited = format!("{text}, edited");
    actions::edit_message(key.clone(), sent.id.clone(), edited.clone(), Vec::new());
    post(&events, |post| post.id == sent.id && post.source == edited);
    actions::delete_message(sent.id.clone());
    // Longer than Mattermost takes, which is 262,144 characters since 12.0.
    send(&key, &channel.id, "", &"a".repeat(270_000), Vec::new());
    let failed = post(&events, |post| post.failed.is_some());
    assert!(failed.can_delete && !failed.can_edit && !failed.sending);
    actions::delete_message(failed.id.clone());
    first(&events, |event| match event {
        CoreEvent::Channel { id, .. } => messages(&id)
            .iter()
            .all(|post| post.id != sent.id && post.id != failed.id)
            .then_some(()),
        _ => None,
    });

    let name = format!("Phone {}", jiff::Timestamp::now().as_millisecond());
    actions::create_channel(key.clone(), name.clone(), "From a phone".into(), false);
    let made = first(&events, |event| match event {
        CoreEvent::Opened { channel, .. } if channel.name == name => Some(channel),
        _ => None,
    });
    assert!(made.can_leave && made.purpose == "From a phone");
    actions::open_channel(made.id.clone());
    for mute in [true, false] {
        actions::mute_channel(made.id.clone(), mute, None);
        first(&events, |event| match event {
            CoreEvent::Home { sections, .. } => sections
                .iter()
                .flat_map(|section| &section.channels)
                .any(|row| row.id == made.id && row.muted == mute)
                .then_some(()),
            _ => None,
        });
    }
    let renamed = format!("{name} again");
    let header = "Ask **here**".to_owned();
    actions::change_channel(
        key.clone(),
        made.id.clone(),
        renamed.clone(),
        "Still a phone".into(),
        header.clone(),
    );
    first(&events, |event| match event {
        CoreEvent::About { channel_id, about } => (channel_id == made.id
            && about.header == header
            && about.can_post
            && about.can_edit
            && about.can_remove
            && about.can_archive)
            .then_some(()),
        _ => None,
    });
    actions::favorite_channel(made.id.clone(), true);
    first(&events, |event| match event {
        CoreEvent::Home { sections, .. } => sections
            .iter()
            .flat_map(|section| &section.channels)
            .any(|row| {
                row.id == made.id
                    && row.name == renamed
                    && row.purpose == "Still a phone"
                    && row.favorite
            })
            .then_some(()),
        _ => None,
    });
    actions::find_addable(made.id.clone());
    let person = first(&events, |event| match event {
        CoreEvent::Addable { rows, .. } => rows.into_iter().next(),
        _ => None,
    });
    actions::add_members(made.id.clone(), vec![person.id.clone()]);
    first(&events, |event| match event {
        CoreEvent::Members { rows, .. } => rows.iter().any(|r| r.id == person.id).then_some(()),
        _ => None,
    });
    actions::remove_member(made.id.clone(), person.id.clone());
    first(&events, |event| match event {
        CoreEvent::Members { rows, .. } => rows.iter().all(|r| r.id != person.id).then_some(()),
        _ => None,
    });
    let listed = |joined: bool| {
        actions::browse_channels();
        first(&events, |event| match event {
            CoreEvent::Directory { rows } => rows.into_iter().find(|r| r.channel.id == made.id),
            _ => None,
        })
        .joined
            == joined
    };
    assert!(listed(true));
    actions::leave_channel(made.id.clone());
    first(&events, |event| match event {
        CoreEvent::Home { sections, .. } => sections
            .iter()
            .all(|section| section.channels.iter().all(|c| c.id != made.id))
            .then_some(()),
        _ => None,
    });
    assert!(listed(false));
    actions::join_channel(made.id.clone());
    first(&events, |event| match event {
        CoreEvent::Opened { channel, .. } => (channel.id == made.id).then_some(()),
        _ => None,
    });

    actions::archive_channel(made.id.clone());
    first(&events, |event| match event {
        CoreEvent::Home { sections, .. } => sections
            .iter()
            .all(|section| section.channels.iter().all(|c| c.id != made.id))
            .then_some(()),
        _ => None,
    });

    let notes = folder.path().join("notes.txt");
    std::fs::write(&notes, "Bring the plans.").unwrap();
    let notes = notes.to_string_lossy().into_owned();
    let (id, name) = ("upload".to_owned(), "notes.txt".to_owned());
    assert!(actions::upload(
        key.clone(),
        id,
        channel.id.clone(),
        notes,
        name.clone(),
        0,
        0
    ));
    let file_id = first(&events, |event| match event {
        CoreEvent::Upload {
            state: Transfer::Done { result },
            ..
        } => Some(result),
        _ => None,
    });
    let word = format!("Zebra{}", jiff::Timestamp::now().as_millisecond());
    send(&key, &channel.id, "", &word, vec![file_id]);
    let sent = post(&events, |post| post.source == word && !post.sending);
    actions::download(sent.files[0].id.clone(), name);
    let path = first(&events, |event| match event {
        CoreEvent::Download {
            state: Transfer::Done { result },
            ..
        } => Some(result),
        _ => None,
    });
    assert_eq!(std::fs::read_to_string(path).unwrap(), "Bring the plans.");
    actions::load_files(channel.id.clone());
    first(&events, |event| match event {
        CoreEvent::Files { rows, .. } => rows
            .iter()
            .any(|file| file.post_id == sent.id && file.name == "notes.txt" && file.size == 16)
            .then_some(()),
        _ => None,
    });
    actions::search(word, 0, false);
    first(&events, |event| match event {
        CoreEvent::Found { rows, .. } => rows.iter().any(|r| r.post_id == sent.id).then_some(()),
        _ => None,
    });
    actions::set_saved(sent.id.clone(), true);
    actions::load_saved();
    first(&events, |event| match event {
        CoreEvent::Saved { rows } => rows.iter().any(|r| r.post_id == sent.id).then_some(()),
        _ => None,
    });
    // A reply is only in its thread, so that is what a jump to it names.
    actions::open_thread(sent.id.clone());
    send(&key, &channel.id, &sent.id, "A reply", Vec::new());
    let reply = first(&events, |event| match event {
        CoreEvent::Thread { root_id, .. } => messages(&root_id)
            .into_iter()
            .find(|post| post.source == "A reply" && !post.sending),
        _ => None,
    });
    actions::show_message(channel.id.clone(), reply.id.clone());
    first(&events, |event| match event {
        CoreEvent::InThread { post_id, root_id } => {
            (post_id == reply.id && root_id == sent.id).then_some(())
        }
        _ => None,
    });
    actions::delete_message(sent.id);

    you::set_presence(Presence::Busy, None);
    changed(&events, |me| me.presence == Some(Presence::Busy));
    let end = (jiff::Timestamp::now().as_second() + 3600) * 1000;
    you::set_status(
        key.clone(),
        "house".into(),
        "At home".into(),
        ClearAfter::Hour,
        Some(end),
    );
    changed(&events, |me| {
        let status = me.status.as_ref();
        status.is_some_and(|status| status.text == "At home" && status.until == end)
    });
    you::clear_status();
    changed(&events, |me| me.status.is_none());
    you::set_profile(
        key.clone(),
        Profile {
            first_name: "Grace".into(),
            last_name: "Hopper".into(),
            ..Profile::default()
        },
        String::new(),
    );
    changed(&events, |me| me.name == "Grace Hopper");

    account::sign_out();
    assert!(!signed_out(&events));
}
