//! The Linux backend against a stand-in notification service on a private
//! session bus (#216): a notification posts with Matty's name and desktop
//! entry, clicking it reports the post, reading its channel closes it, and
//! the badge goes out as the Unity launcher signal. The Mattermost apps'
//! sounds go to the service only when it plays sounds, so its Do not
//! disturb and mute rules hold; otherwise it plays its theme's sound, and
//! no sound player runs beside it.
#![cfg(target_os = "linux")]
#![allow(clippy::unwrap_used, clippy::expect_used, missing_docs)]

use std::collections::HashMap;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_lite::{StreamExt as _, future};
use matty_notify::{Badge, Clicked, Notification, Sound, SoundStyle};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::OwnedValue;

#[derive(Default)]
struct Calls {
    notified: Vec<(String, String, String, Vec<String>)>,
    /// Each notification's sound hints: its `sound-file` and `sound-name`,
    /// and whether it asked for `suppress-sound`.
    sounds: Vec<(Option<String>, Option<String>, bool)>,
    closed: Vec<u32>,
    /// The connection each notification came from.
    owners: Vec<String>,
}

/// The stand-in service: what it was asked, and the capabilities it
/// answers with, or none when asking them fails.
struct Service(Arc<Mutex<Calls>>, Option<Vec<String>>);

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Service {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: String,
        _replaces_id: u32,
        _app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        _expire_timeout: i32,
        #[zbus(header)] header: zbus::message::Header<'_>,
    ) -> u32 {
        let text = |name: &str| {
            hints
                .get(name)
                .map(|value| String::try_from(value.clone()).unwrap())
        };
        let quiet = hints
            .get("suppress-sound")
            .is_some_and(|value| bool::try_from(value).unwrap());
        let mut calls = self.0.lock().unwrap();
        calls
            .sounds
            .push((text("sound-file"), text("sound-name"), quiet));
        calls.owners.push(header.sender().unwrap().to_string());
        calls.notified.push((app_name, summary, body, actions));
        u32::try_from(calls.notified.len()).unwrap()
    }

    async fn close_notification(
        &self,
        id: u32,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        self.0.lock().unwrap().closed.push(id);
        Self::notification_closed(&emitter, id, 3).await.unwrap();
    }

    fn get_capabilities(&self) -> zbus::fdo::Result<Vec<String>> {
        self.1
            .clone()
            .ok_or_else(|| zbus::fdo::Error::Failed("no capabilities today".into()))
    }

    fn get_server_information(&self) -> (String, String, String, String) {
        ("stand-in".into(), "matty".into(), "1".into(), "1.2".into())
    }

    #[zbus(signal)]
    async fn action_invoked(emitter: &SignalEmitter<'_>, id: u32, action: &str)
    -> zbus::Result<()>;

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;
}

/// Set in the copy of this test that runs on the private bus.
const ON_PRIVATE_BUS: &str = "MATTY_NOTIFY_ON_PRIVATE_BUS";

/// The file the stand-in sound players note each run in.
const PLAYED: &str = "MATTY_NOTIFY_PLAYED";

/// The sound players the backend knows, stood in for on the child's PATH.
const PLAYERS: [&str; 3] = ["canberra-gtk-play", "pw-play", "paplay"];

/// Runs `test` again in a child process whose session bus is a private
/// `dbus-daemon`, so the backend finds the stand-in service and nothing
/// reaches the desktop's own. Its cache folder is a fresh one, and its
/// sound players are stand-ins that only note that they ran, so no test
/// makes a sound. Returns whether this is that child.
fn on_private_bus(test: &str) -> bool {
    if std::env::var_os(ON_PRIVATE_BUS).is_some() {
        return true;
    }
    let home = std::env::temp_dir().join(format!("matty-notify-{test}-{}", std::process::id()));
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    for player in PLAYERS {
        let path = bin.join(player);
        std::fs::write(
            &path,
            "#!/bin/sh\necho \"$0 $*\" >>\"$MATTY_NOTIFY_PLAYED\"\n",
        )
        .unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o755);
        std::fs::set_permissions(&path, permissions).unwrap();
    }
    let path = std::env::join_paths(std::iter::once(bin.clone()).chain(std::env::split_paths(
        &std::env::var_os("PATH").unwrap_or_default(),
    )))
    .unwrap();
    let mut daemon = Command::new("dbus-daemon")
        .args(["--session", "--nofork", "--print-address"])
        .stdout(Stdio::piped())
        .spawn()
        .expect("dbus-daemon runs");
    let mut address = String::new();
    let stdout = daemon.stdout.take().unwrap();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(stdout), &mut address).unwrap();
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--nocapture", "--test-threads=1"])
        .env("DBUS_SESSION_BUS_ADDRESS", address.trim())
        .env(ON_PRIVATE_BUS, "1")
        .env("PATH", path)
        .env("XDG_CACHE_HOME", home.join("cache"))
        .env(PLAYED, home.join("played"))
        .status();
    let _ = daemon.kill();
    let _ = daemon.wait();
    let _ = std::fs::remove_dir_all(&home);
    assert!(
        status.unwrap().success(),
        "{test} failed on the private bus"
    );
    false
}

async fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    for _ in 0..200 {
        if done() {
            return;
        }
        async_io::Timer::after(Duration::from_millis(10)).await;
    }
    panic!("{what} never happened");
}

#[test]
fn notifications_post_open_and_close_through_the_service() {
    if !on_private_bus("notifications_post_open_and_close_through_the_service") {
        return;
    }
    future::block_on(async {
        let calls = Arc::new(Mutex::new(Calls::default()));
        let service = zbus::connection::Builder::session()
            .unwrap()
            .name("org.freedesktop.Notifications")
            .unwrap()
            .serve_at(
                "/org/freedesktop/Notifications",
                Service(calls.clone(), Some(vec!["actions".into(), "body".into()])),
            )
            .unwrap()
            .build()
            .await
            .unwrap();
        let watcher = zbus::Connection::session().await.unwrap();
        let rule = zbus::MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface("com.canonical.Unity.LauncherEntry")
            .unwrap()
            .build();
        let mut badges = zbus::MessageStream::for_match_rule(rule, &watcher, None)
            .await
            .unwrap();

        let (clicked_tx, clicked_rx) = async_channel::unbounded();
        let notifier = matty_notify::backend::platform(clicked_tx);
        notifier.show(&Notification {
            title: "town-square".into(),
            body: "Ada: ship it <now>".into(),
            image: None,
            channel_id: "c1".into(),
            post_id: "p1".into(),
            root_id: "r1".into(),
            mention: true,
            sound: None,
        });
        eventually("the notification", || {
            !calls.lock().unwrap().notified.is_empty()
        })
        .await;
        let (app, summary, body, actions) = calls.lock().unwrap().notified[0].clone();
        assert_eq!(app, "Matty");
        assert_eq!(summary, "town-square");
        assert_eq!(body, "Ada: ship it &lt;now&gt;");
        assert_eq!(actions, ["default", "Open"]);

        // Clicking it reports the post and its thread.
        let emitter = service
            .object_server()
            .interface::<_, Service>("/org/freedesktop/Notifications")
            .await
            .unwrap();
        Service::action_invoked(emitter.signal_emitter(), 1, "default")
            .await
            .unwrap();
        let opened = future::or(async { clicked_rx.recv().await.ok() }, async {
            async_io::Timer::after(Duration::from_secs(2)).await;
            None
        })
        .await;
        assert_eq!(
            opened,
            Some(Clicked {
                channel_id: "c1".into(),
                post_id: "p1".into(),
                root_id: "r1".into(),
                activation_token: None,
            })
        );

        // A second one closes when its channel is read.
        notifier.show(&Notification {
            title: "town-square".into(),
            body: "Ada: and this".into(),
            image: None,
            channel_id: "c1".into(),
            post_id: "p2".into(),
            root_id: String::new(),
            mention: false,
            sound: None,
        });
        eventually("the second notification", || {
            calls.lock().unwrap().notified.len() == 2
        })
        .await;
        notifier.withdraw("c1");
        eventually("closing it", || calls.lock().unwrap().closed == [2]).await;

        // The badge reaches the launcher.
        notifier.set_badge(Badge::Mentions(3));
        let message = future::or(async { badges.next().await }, async {
            async_io::Timer::after(Duration::from_secs(2)).await;
            None
        })
        .await
        .expect("a badge signal")
        .unwrap();
        let (app_uri, properties): (String, HashMap<String, OwnedValue>) =
            message.body().deserialize().unwrap();
        assert_eq!(app_uri, "application://dev.arya.matty.desktop");
        assert_eq!(i64::try_from(&properties["count"]).unwrap(), 3);
        assert!(bool::try_from(&properties["count-visible"]).unwrap());
    });
}

/// Serves the stand-in service with `capabilities`, or with asking for them
/// failing, posts a Ripple notification in the Mattermost apps' sounds, and
/// returns its sound hints once the service has it, with the sound players
/// that ran by then.
async fn mattermost_ripple(
    capabilities: Option<Vec<String>>,
) -> ((Option<String>, Option<String>, bool), String) {
    let calls = Arc::new(Mutex::new(Calls::default()));
    let _service = zbus::connection::Builder::session()
        .unwrap()
        .name("org.freedesktop.Notifications")
        .unwrap()
        .serve_at(
            "/org/freedesktop/Notifications",
            Service(calls.clone(), capabilities),
        )
        .unwrap()
        .build()
        .await
        .unwrap();
    let (clicked, _clicks) = async_channel::unbounded();
    let notifier = matty_notify::backend::platform(clicked);
    notifier.set_sound_style(SoundStyle::Mattermost);
    notifier.show(&Notification {
        title: "town-square".into(),
        body: "Ada: hi".into(),
        channel_id: "c1".into(),
        post_id: "p1".into(),
        sound: Some(Sound::Ripple),
        ..Notification::default()
    });
    eventually("the notification", || {
        !calls.lock().unwrap().sounds.is_empty()
    })
    .await;
    // A player started beside the notification would have run by now.
    async_io::Timer::after(Duration::from_millis(500)).await;
    let played = std::fs::read_to_string(std::env::var_os(PLAYED).unwrap()).unwrap_or_default();
    let hints = calls.lock().unwrap().sounds[0].clone();
    (hints, played)
}

/// A service that plays sounds, as GNOME's, plays the Mattermost file, so
/// its Do not disturb and mute rules decide; nothing else plays it.
#[test]
fn a_service_that_plays_sounds_plays_the_mattermost_file() {
    if !on_private_bus("a_service_that_plays_sounds_plays_the_mattermost_file") {
        return;
    }
    future::block_on(async {
        let capabilities = vec!["actions".into(), "body".into(), "sound".into()];
        let ((file, name, quiet), played) = mattermost_ripple(Some(capabilities)).await;
        let cache = std::path::PathBuf::from(std::env::var_os("XDG_CACHE_HOME").unwrap());
        let expected = cache.join("Matty/sounds/ripple.ogg");
        assert_eq!(file.as_deref(), expected.to_str());
        assert_eq!(
            std::fs::read(&expected).unwrap().get(..4),
            Some(&b"OggS"[..])
        );
        assert_eq!(name, None);
        assert!(!quiet);
        assert_eq!(played, "", "a sound player ran beside the notification");
    });
}

/// A service that plays no sounds, as KDE's, is asked for its own sound,
/// as with the system's sounds chosen: a player beside it would sound
/// through Do not disturb.
#[test]
fn a_service_that_plays_no_sounds_plays_its_own_and_no_player_runs() {
    if !on_private_bus("a_service_that_plays_no_sounds_plays_its_own_and_no_player_runs") {
        return;
    }
    future::block_on(async {
        let capabilities = vec!["actions".into(), "body".into()];
        let ((file, name, quiet), played) = mattermost_ripple(Some(capabilities)).await;
        assert_eq!(file, None);
        assert_eq!(name.as_deref(), Some("message-new-instant"));
        assert!(!quiet);
        assert_eq!(played, "", "a sound player ran beside the notification");
    });
}

/// When asking the service what it does fails, the notification still
/// leaves the sound to the service.
#[test]
fn a_failed_capability_probe_leaves_the_sound_to_the_service() {
    if !on_private_bus("a_failed_capability_probe_leaves_the_sound_to_the_service") {
        return;
    }
    future::block_on(async {
        let ((file, name, quiet), played) = mattermost_ripple(None).await;
        assert_eq!(file, None);
        assert_eq!(name.as_deref(), Some("message-new-instant"));
        assert!(!quiet);
        assert_eq!(played, "", "a sound player ran beside the notification");
    });
}

/// Noctalia sends a click to the notification's owner alone, as three
/// signals in one go: the activation token, the action, and the close. Every
/// click arrives, none lost behind the token before it.
#[test]
fn a_click_sent_right_behind_its_activation_token_arrives() {
    if !on_private_bus("a_click_sent_right_behind_its_activation_token_arrives") {
        return;
    }
    const CLICKS: u32 = 40;
    future::block_on(async {
        let calls = Arc::new(Mutex::new(Calls::default()));
        let service = zbus::connection::Builder::session()
            .unwrap()
            .name("org.freedesktop.Notifications")
            .unwrap()
            .serve_at(
                "/org/freedesktop/Notifications",
                Service(calls.clone(), Some(vec!["actions".into(), "body".into()])),
            )
            .unwrap()
            .build()
            .await
            .unwrap();
        let (clicked_tx, clicked_rx) = async_channel::unbounded();
        let notifier = matty_notify::backend::platform(clicked_tx);
        let mut arrived = 0;
        for id in 1..=CLICKS {
            notifier.show(&Notification {
                title: "town-square".into(),
                body: "Ada: hi".into(),
                channel_id: "c1".into(),
                post_id: format!("p{id}"),
                ..Notification::default()
            });
            eventually("the notification", || {
                calls.lock().unwrap().notified.len() == id as usize
            })
            .await;
            let owner = calls.lock().unwrap().owners[id as usize - 1].clone();
            let signal = |member: &str| {
                zbus::Message::signal(
                    "/org/freedesktop/Notifications",
                    "org.freedesktop.Notifications",
                    member.to_owned(),
                )
                .unwrap()
                .destination(owner.clone())
                .unwrap()
            };
            let token = signal("ActivationToken").build(&(id, "token")).unwrap();
            let action = signal("ActionInvoked").build(&(id, "default")).unwrap();
            let closed = signal("NotificationClosed").build(&(id, 2_u32)).unwrap();
            for message in [token, action, closed] {
                service.send(&message).await.unwrap();
            }
            let click = future::or(async { clicked_rx.recv().await.ok() }, async {
                async_io::Timer::after(Duration::from_millis(500)).await;
                None
            })
            .await;
            arrived += u32::from(click.is_some_and(|click| {
                click.post_id == format!("p{id}")
                    && click.activation_token.as_deref() == Some("token")
            }));
        }
        assert_eq!(arrived, CLICKS, "clicks were lost");
    });
}
