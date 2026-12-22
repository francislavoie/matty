//! Linux notifications through the freedesktop notification service, and
//! the launcher badge through the Unity LauncherEntry signal that GNOME
//! docks, KDE's task manager and others read (#216, PLAN §6.7).
//!
//! The service is on the session bus, which Flatpak's sandbox exposes for
//! `org.freedesktop.Notifications`. Everything runs on one thread, so a
//! slow or missing service never holds up the app: the app's calls only
//! queue a command.
//!
//! One connection posts every notification and one stream reads what the
//! service answers, for as long as the thread runs. A service may send the
//! activation token, the click and the close of a notification in one go
//! (Noctalia does), so a stream opened anew for each signal, as
//! notify-rust's is, loses the click behind the token.
//!
//! With the Mattermost apps' sounds chosen, the sound file is written to the
//! cache folder for the service to play through the `sound-file` hint, as
//! GNOME's does, so its Do not disturb and mute rules decide. A service
//! that plays no sounds (it lacks the `sound` capability, as KDE's and most
//! others), or that cannot be asked, gets the theme's sound by name, as
//! with the system's sounds chosen: a player beside it would sound through
//! Do not disturb. Only the preview in Settings plays the file itself.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command as Process;

use async_channel::{Receiver, Sender};
use futures_lite::StreamExt as _;
use zbus::zvariant::Value;

use crate::{Badge, Clicked, Notification, Notifier, Sound, SoundStyle};

/// The desktop entry Matty installs, `packaging/linux/dev.arya.matty.desktop`,
/// named for the app id the windows carry.
pub const DESKTOP_ENTRY: &str = "dev.arya.matty";

/// The freedesktop sound theme's name for an incoming instant message,
/// which GNOME, KDE and the other notification services play.
const SOUND_NAME: &str = "message-new-instant";

/// The notification service's name, which is its interface's too.
const SERVICE: &str = "org.freedesktop.Notifications";
const SERVICE_PATH: &str = "/org/freedesktop/Notifications";

/// How many signals wait while the service answers a call. A service may
/// send every app's signals to all of them.
const WAITING_SIGNALS: usize = 1024;

/// Where the badge signal comes from. Docks match it to the app by the
/// desktop entry it names, not by this path.
const LAUNCHER_PATH: &str = "/com/canonical/unity/launcherentry/matty";

enum Command {
    Show(Notification),
    Withdraw(String),
    Badge(Badge),
    SoundStyle(SoundStyle),
    /// Runs once the commands before it are done.
    Flush(Box<dyn FnOnce() + Send>),
}

/// Posts to the freedesktop notification service.
pub struct Freedesktop {
    commands: Sender<Command>,
}

impl Freedesktop {
    /// Starts the notification thread. Clicks arrive on `clicked`.
    pub fn new(clicked: Sender<Clicked>) -> Option<Self> {
        let (commands, receiver) = async_channel::unbounded();
        std::thread::Builder::new()
            .name("notifications".into())
            .spawn(move || run(receiver, clicked))
            .map_err(|error| tracing::warn!(%error, "no notification thread"))
            .ok()?;
        Some(Self { commands })
    }

    fn send(&self, command: Command) {
        if self.commands.try_send(command).is_err() {
            tracing::debug!("the notification thread has stopped");
        }
    }
}

impl Notifier for Freedesktop {
    fn show(&self, notification: &Notification) {
        self.send(Command::Show(notification.clone()));
    }

    fn withdraw(&self, channel_id: &str) {
        self.send(Command::Withdraw(channel_id.to_owned()));
    }

    fn set_badge(&self, badge: Badge) {
        self.send(Command::Badge(badge));
    }

    fn set_sound_style(&self, style: SoundStyle) {
        self.send(Command::SoundStyle(style));
    }

    /// Docks keep the last LauncherEntry count of an app that quit, so the
    /// clear has to reach the bus before the process ends.
    fn clear_on_quit(&self) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()>>> {
        self.send(Command::Badge(Badge::Clear));
        let (done, flushed) = async_channel::bounded(1);
        self.send(Command::Flush(Box::new(move || {
            let _ = done.try_send(());
        })));
        Box::pin(async move {
            let _ = flushed.recv().await;
        })
    }
}

/// Closing the window can end the app without a quit to wait on: the
/// badge clears here too, waiting a moment for the bus.
impl Drop for Freedesktop {
    fn drop(&mut self) {
        self.send(Command::Badge(Badge::Clear));
        let (done, flushed) = std::sync::mpsc::sync_channel(1);
        self.send(Command::Flush(Box::new(move || {
            let _ = done.try_send(());
        })));
        let _ = flushed.recv_timeout(std::time::Duration::from_millis(250));
    }
}

/// The notifications on screen, by the id the service gave each: where a
/// click on it goes, with the activation token once the service sent one.
type Shown = HashMap<u32, Clicked>;

/// What the service said about a notification on screen.
#[derive(Debug, PartialEq, Eq)]
enum Signal {
    /// The token that lets the window it opens take the focus, sent right
    /// before the action it is for.
    ActivationToken(u32, String),
    Action(u32, String),
    Closed(u32),
}

impl Signal {
    fn read(message: &zbus::Message) -> Option<Self> {
        let header = message.header();
        let body = message.body();
        match header.member()?.as_str() {
            "ActivationToken" => {
                let (id, token) = body.deserialize().ok()?;
                Some(Self::ActivationToken(id, token))
            }
            "ActionInvoked" => {
                let (id, action) = body.deserialize().ok()?;
                Some(Self::Action(id, action))
            }
            "NotificationClosed" => {
                let (id, _reason): (u32, u32) = body.deserialize().ok()?;
                Some(Self::Closed(id))
            }
            _ => None,
        }
    }
}

/// Takes in `signal`, and returns where to go when it is a click. The
/// signals of other apps' notifications, which some services send to
/// everyone, name ids that are not in `shown`.
fn heard(shown: &mut Shown, signal: Signal) -> Option<Clicked> {
    match signal {
        Signal::ActivationToken(id, token) => {
            shown.get_mut(&id)?.activation_token = Some(token).filter(|token| !token.is_empty());
            None
        }
        Signal::Action(id, action) => {
            let clicked = shown.remove(&id)?;
            is_open(&action).then_some(clicked)
        }
        Signal::Closed(id) => {
            shown.remove(&id);
            None
        }
    }
}

/// The session bus, and the notification service's signals on it.
struct Session {
    connection: zbus::Connection,
    signals: zbus::MessageStream,
}

enum Next {
    Command(Command),
    Signal(Signal),
    /// The bus is gone; the next command connects again.
    Disconnected,
    /// The app let go of the notifier.
    Done,
}

/// The app's next command or the service's next signal.
async fn next(commands: &Receiver<Command>, session: &mut Option<Session>) -> Next {
    let command = async {
        match commands.recv().await {
            Ok(command) => Next::Command(command),
            Err(_) => Next::Done,
        }
    };
    let Some(session) = session else {
        return command.await;
    };
    let signal = async {
        loop {
            match session.signals.next().await {
                Some(Ok(message)) => {
                    if let Some(signal) = Signal::read(&message) {
                        return Next::Signal(signal);
                    }
                }
                Some(Err(error)) => tracing::debug!(%error, "a notification signal"),
                None => return Next::Disconnected,
            }
        }
    };
    futures_lite::future::or(signal, command).await
}

fn run(commands: Receiver<Command>, clicked: Sender<Clicked>) {
    futures_lite::future::block_on(async move {
        let mut session: Option<Session> = None;
        let mut shown = Shown::new();
        let mut style = SoundStyle::System;
        // Whether the service plays sounds, asked until it answers.
        let mut service_sounds: Option<bool> = None;
        loop {
            let command = match next(&commands, &mut session).await {
                Next::Command(command) => command,
                Next::Signal(signal) => {
                    if let Some(target) = heard(&mut shown, signal) {
                        let _ = clicked.send(target).await;
                    }
                    continue;
                }
                Next::Disconnected => {
                    tracing::debug!("the session bus is gone");
                    session = None;
                    shown.clear();
                    continue;
                }
                Next::Done => return,
            };
            match command {
                Command::Show(mut notification) => {
                    notification.sound = crate::sound::throttled(notification.sound, style);
                    let Some(connection) = connect(&mut session).await else {
                        continue;
                    };
                    let mut file = None;
                    if let (SoundStyle::Mattermost, Some(sound)) = (style, notification.sound) {
                        if service_sounds.is_none() {
                            service_sounds = plays_sounds(connection).await;
                        }
                        if service_sounds == Some(true) {
                            file = written(sound);
                        }
                    }
                    if let Some(id) = show(connection, &notification, file.as_deref()).await {
                        let target = Clicked {
                            channel_id: notification.channel_id,
                            post_id: notification.post_id,
                            root_id: notification.root_id,
                            activation_token: None,
                        };
                        shown.insert(id, target);
                    }
                }
                Command::Withdraw(channel_id) => {
                    let ids: Vec<u32> = shown
                        .extract_if(|_, clicked| clicked.channel_id == channel_id)
                        .map(|(id, _)| id)
                        .collect();
                    if ids.is_empty() {
                        continue;
                    }
                    if let Some(connection) = connect(&mut session).await {
                        for id in ids {
                            close(connection, id).await;
                        }
                    }
                }
                Command::Badge(badge) => {
                    if let Some(connection) = connect(&mut session).await {
                        set_badge(connection, badge).await;
                    }
                }
                Command::SoundStyle(chosen) => style = chosen,
                Command::Flush(done) => done(),
            }
        }
    });
}

/// Whether `action` means the person opened the notification: its body,
/// or the Open button on desktops that show actions as buttons.
fn is_open(action: &str) -> bool {
    action == OPEN
}

/// The action a click on the notification itself invokes.
const OPEN: &str = "default";

/// The session bus, connected the first time it is needed and already
/// listening to the notification service.
async fn connect(session: &mut Option<Session>) -> Option<&zbus::Connection> {
    if session.is_none() {
        *session = listen()
            .await
            .map_err(|error| tracing::debug!(%error, "no session bus"))
            .ok();
    }
    session.as_ref().map(|session| &session.connection)
}

async fn listen() -> zbus::Result<Session> {
    let connection = zbus::Connection::session().await?;
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(SERVICE)?
        .path(SERVICE_PATH)?
        .build();
    let signals =
        zbus::MessageStream::for_match_rule(rule, &connection, Some(WAITING_SIGNALS)).await?;
    Ok(Session {
        connection,
        signals,
    })
}

/// Whether the notification service plays the sounds notifications ask
/// for: the spec's `sound` capability. `None` when it cannot be asked.
async fn plays_sounds(session: &zbus::Connection) -> Option<bool> {
    session
        .call_method(
            Some(SERVICE),
            SERVICE_PATH,
            Some(SERVICE),
            "GetCapabilities",
            &(),
        )
        .await
        .map_err(|error| tracing::debug!(%error, "no capabilities"))
        .ok()
        .and_then(|reply| reply.body().deserialize::<Vec<String>>().ok())
        .map(|capabilities| capabilities.iter().any(|name| name == "sound"))
}

/// Posts `notification` and returns the id the service gave it.
async fn show(
    session: &zbus::Connection,
    notification: &Notification,
    file: Option<&Path>,
) -> Option<u32> {
    let reply = session
        .call_method(
            Some(SERVICE),
            SERVICE_PATH,
            Some(SERVICE),
            "Notify",
            &(
                "Matty",       // i18n-ignore: the app's name
                0_u32,         // Replaces no other.
                DESKTOP_ENTRY, // The icon.
                notification.title.as_str(),
                escape(&notification.body),
                &[OPEN, "Open"][..],
                hints(notification, file),
                -1_i32, // For as long as the service likes.
            ),
        )
        .await
        .map_err(|error| tracing::debug!(%error, "no notification service"))
        .ok()?;
    reply.body().deserialize().ok()
}

/// Takes a notification off the screen.
async fn close(session: &zbus::Connection, id: u32) {
    if let Err(error) = session
        .call_method(
            Some(SERVICE),
            SERVICE_PATH,
            Some(SERVICE),
            "CloseNotification",
            &id,
        )
        .await
    {
        tracing::debug!(%error, "the notification was gone already");
    }
}

/// What the service is told beside the text. With a sound, it plays
/// `file`, or else the sound theme's new-message sound; without one it
/// stays quiet.
fn hints(
    notification: &Notification,
    file: Option<&Path>,
) -> HashMap<&'static str, Value<'static>> {
    let mut hints = HashMap::from([
        ("desktop-entry", Value::from(DESKTOP_ENTRY)),
        ("category", Value::from("im.received")),
    ]);
    let (name, value) = match (notification.sound, file.and_then(Path::to_str)) {
        (Some(_), Some(file)) => ("sound-file", Value::from(file.to_owned())),
        (Some(_), None) => ("sound-name", Value::from(SOUND_NAME)),
        (None, _) => ("suppress-sound", Value::from(true)),
    };
    hints.insert(name, value);
    // The author's picture beside the text, as GNOME, KDE and others draw
    // `image-path`; the app icon stays the notification's own icon.
    if let Some(image) = notification.image.as_ref().and_then(|path| path.to_str()) {
        hints.insert("image-path", Value::from(image.to_owned()));
    }
    hints
}

/// Plays the Mattermost file for `sound` with a sound player, off the
/// caller's thread: the preview in Settings.
pub(crate) fn play(sound: Sound) {
    if let Err(error) = std::thread::Builder::new()
        .name("sound".into())
        .spawn(move || {
            if let Some(path) = written(sound) {
                run_player(&path);
            }
        })
    {
        tracing::debug!(%error, "no sound thread");
    }
}

/// Runs the first sound player installed on `path` until it ends. A player
/// that runs and fails (event sounds turned off, say) is the answer: the
/// next one would play over the person's choice.
fn run_player(path: &Path) {
    for mut player in players(path) {
        match player.status() {
            Ok(_) => return,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
            Err(error) => {
                tracing::debug!(%error, "the sound player failed");
                return;
            }
        }
    }
    tracing::debug!("no sound player is installed");
}

/// The sound players to try on `path`, in order: libcanberra's, which
/// keeps to the desktop's event sound settings, then PipeWire's and
/// PulseAudio's, as notification sounds.
fn players(path: &Path) -> [Process; 3] {
    let mut canberra = Process::new("canberra-gtk-play");
    canberra
        .arg("--description=Notification")
        .arg("--file")
        .arg(path);
    let mut pipewire = Process::new("pw-play");
    pipewire.args(["--media-role", "Notification"]).arg(path);
    let mut pulse = Process::new("paplay");
    pulse.arg("--property=media.role=event").arg(path);
    [canberra, pipewire, pulse]
}

/// The Mattermost file for `sound`, written to the cache folder once: the
/// notification service plays it from there, which also works from inside
/// Flatpak, whose cache folder is in the home folder.
fn written(sound: Sound) -> Option<PathBuf> {
    let dir = dirs::cache_dir()?.join("Matty").join("sounds"); // i18n-ignore: a folder
    write_once(&dir, sound)
}

fn write_once(dir: &Path, sound: Sound) -> Option<PathBuf> {
    let path = dir.join(sound.file_name());
    let bytes = sound.mattermost_file();
    let current = std::fs::metadata(&path)
        .ok()
        .is_some_and(|meta| meta.len() == bytes.len() as u64);
    if !current {
        let written = std::fs::create_dir_all(dir).and_then(|()| std::fs::write(&path, bytes));
        if let Err(error) = written {
            tracing::debug!(%error, "the sound file could not be written");
            return None;
        }
    }
    Some(path)
}

/// The body as plain text: services that support markup read `<`, `>` and
/// `&` in a message as tags.
fn escape(body: &str) -> String {
    let mut escaped = String::with_capacity(body.len());
    for character in body.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// The Unity LauncherEntry properties for `badge`. Docks show a number, so
/// an unread channel without mentions shows nothing.
fn launcher_properties(badge: Badge) -> (i64, bool) {
    match badge {
        Badge::Mentions(count) => (i64::try_from(count).unwrap_or(i64::MAX), true),
        Badge::Unread | Badge::Clear => (0, false),
    }
}

async fn set_badge(session: &zbus::Connection, badge: Badge) {
    let (count, visible) = launcher_properties(badge);
    let properties: HashMap<&str, Value<'_>> = HashMap::from([
        ("count", Value::from(count)),
        ("count-visible", Value::from(visible)),
    ]);
    let app_uri = format!("application://{DESKTOP_ENTRY}.desktop");
    if let Err(error) = session
        .emit_signal(
            None::<()>,
            LAUNCHER_PATH,
            "com.canonical.Unity.LauncherEntry",
            "Update",
            &(app_uri, properties),
        )
        .await
    {
        tracing::debug!(%error, "badge");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_body_is_escaped_for_services_that_read_markup() {
        assert_eq!(escape("a <b> & c"), "a &lt;b&gt; &amp; c");
        assert_eq!(escape("plain"), "plain");
    }

    #[test]
    fn the_launcher_shows_mentions_only() {
        assert_eq!(launcher_properties(Badge::Mentions(4)), (4, true));
        assert_eq!(launcher_properties(Badge::Unread), (0, false));
        assert_eq!(launcher_properties(Badge::Clear), (0, false));
    }

    fn on_screen() -> Shown {
        let target = Clicked {
            channel_id: "c1".into(),
            post_id: "p1".into(),
            root_id: "r1".into(),
            activation_token: None,
        };
        Shown::from([(7, target)])
    }

    #[test]
    fn opening_is_the_default_action_and_nothing_else() {
        let action = |id, action: &str| {
            let mut shown = on_screen();
            heard(&mut shown, Signal::Action(id, action.into())).map(|clicked| clicked.post_id)
        };
        assert_eq!(action(7, "default").as_deref(), Some("p1"));
        assert_eq!(action(7, "other"), None);
        assert_eq!(action(8, "default"), None, "another app's");
        let mut shown = on_screen();
        assert_eq!(heard(&mut shown, Signal::Closed(7)), None);
        assert!(shown.is_empty());
    }

    /// The token before a click goes with it, for the window to take the
    /// focus with.
    #[test]
    fn a_click_carries_its_activation_token() {
        let mut shown = on_screen();
        let token = |id, token: &str| Signal::ActivationToken(id, token.into());
        assert_eq!(heard(&mut shown, token(8, "another app's")), None);
        assert_eq!(heard(&mut shown, token(7, "token")), None);
        let clicked = heard(&mut shown, Signal::Action(7, "default".into())).unwrap();
        assert_eq!(clicked.activation_token.as_deref(), Some("token"));
    }

    fn hint(hints: &HashMap<&'static str, Value<'static>>, name: &str) -> Option<String> {
        hints
            .get(name)
            .map(|value| String::try_from(value.try_clone().unwrap()).unwrap())
    }

    #[test]
    fn a_notification_names_its_desktop_entry() {
        let notification = Notification {
            title: "town-square".into(),
            body: "Ada: <hi>".into(),
            channel_id: "c1".into(),
            post_id: "p1".into(),
            mention: true,
            ..Notification::default()
        };
        let built = hints(&notification, None);
        assert_eq!(
            hint(&built, "desktop-entry").as_deref(),
            Some(DESKTOP_ENTRY)
        );
        assert_eq!(hint(&built, "category").as_deref(), Some("im.received"));
        assert_eq!(built.get("suppress-sound"), Some(&Value::from(true)));
        assert_eq!(hint(&built, "sound-name"), None);
        // A file for a notification without a sound stays unplayed.
        let built = hints(&notification, Some(Path::new("/cache/bing.ogg")));
        assert_eq!(built.get("suppress-sound"), Some(&Value::from(true)));
        assert_eq!(hint(&built, "sound-file"), None);
    }

    fn ripple() -> Notification {
        Notification {
            title: "town-square".into(),
            body: "Ada: hi".into(),
            channel_id: "c1".into(),
            post_id: "p1".into(),
            sound: Some(crate::Sound::Ripple),
            ..Notification::default()
        }
    }

    #[test]
    fn a_notification_with_a_sound_asks_the_service_to_play_it() {
        let built = hints(&ripple(), None);
        assert_eq!(hint(&built, "sound-name").as_deref(), Some(SOUND_NAME));
        assert_eq!(built.get("suppress-sound"), None);
    }

    /// With the Mattermost apps' sounds chosen, the service plays the
    /// file instead of its theme's sound.
    #[test]
    fn a_mattermost_sound_goes_to_the_service_as_its_file() {
        let built = hints(&ripple(), Some(Path::new("/cache/Matty/sounds/ripple.ogg")));
        assert_eq!(
            hint(&built, "sound-file").as_deref(),
            Some("/cache/Matty/sounds/ripple.ogg")
        );
        assert_eq!(hint(&built, "sound-name"), None);
        assert_eq!(built.get("suppress-sound"), None);
    }

    /// The file is written once, and again only when it changed.
    #[test]
    fn a_mattermost_sound_is_written_to_the_cache_once() {
        let dir = std::env::temp_dir().join(format!("matty-sounds-{}", std::process::id()));
        let path = write_once(&dir, crate::Sound::Ripple).unwrap();
        assert_eq!(path, dir.join("ripple.ogg"));
        assert_eq!(
            std::fs::read(&path).unwrap(),
            crate::Sound::Ripple.mattermost_file()
        );
        std::fs::write(&path, b"stale").unwrap();
        write_once(&dir, crate::Sound::Ripple).unwrap();
        assert_eq!(
            std::fs::read(&path).unwrap(),
            crate::Sound::Ripple.mattermost_file()
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// The players are asked to play the file as an event sound; nothing
    /// is run here.
    #[test]
    fn the_players_play_the_file_as_a_notification_sound() {
        let path = Path::new("/cache/Matty/sounds/bing.ogg");
        let commands: Vec<(String, Vec<String>)> = players(path)
            .iter()
            .map(|player| {
                (
                    player.get_program().to_string_lossy().into_owned(),
                    player
                        .get_args()
                        .map(|arg| arg.to_string_lossy().into_owned())
                        .collect(),
                )
            })
            .collect();
        let file = path.to_string_lossy().into_owned();
        assert_eq!(
            commands,
            [
                (
                    "canberra-gtk-play".to_owned(),
                    vec![
                        "--description=Notification".to_owned(),
                        "--file".to_owned(),
                        file.clone(),
                    ]
                ),
                (
                    "pw-play".to_owned(),
                    vec![
                        "--media-role".to_owned(),
                        "Notification".to_owned(),
                        file.clone()
                    ]
                ),
                (
                    "paplay".to_owned(),
                    vec!["--property=media.role=event".to_owned(), file]
                ),
            ]
        );
    }
}
