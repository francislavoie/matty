//! Sample data for looking at the design before sync exists.
//!
//! Run Matty with `MATTY_PREVIEW=1` and the views render the fixtures below
//! instead of their loading and empty states. Nothing here talks to a server
//! or is reachable without the variable, and the screenshots in
//! `docs/screenshots/design-*` are taken this way (DESIGN.md §6).

use serde_json::json;

use crate::login::{LoginModel, LoginStep, SignInMethods, SsoProvider};
use crate::sidebar::{Category, CategoryKind, ChannelKind, ChannelRow, Presence, SidebarModel};

thread_local! {
    /// The UI thread's preview value; each test has a thread of its own.
    static VALUE: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// Sets the preview value where there is no environment (the web build reads
/// it from the page's `?preview=` query).
pub fn set(value: String) {
    VALUE.set(Some(value));
}

fn value() -> Option<String> {
    VALUE
        .with_borrow(Clone::clone)
        .or_else(|| std::env::var("MATTY_PREVIEW").ok())
}

/// Whether the preview is the one `MATTY_PREVIEW` names.
fn preview_is(name: &str) -> bool {
    value().as_deref() == Some(name)
}

/// The group message. `MATTY_PREVIEW=long-names` names it after everyone in
/// it, as Mattermost names a group nobody renamed, so headers have a name too
/// long for them to show whole.
fn group_row() -> ChannelRow {
    if preview_is("long-names") {
        ChannelRow::new(
            "priya-sam",
            "Priya Nair, Sam Okafor, Lena Fischer, Jonas Weber, Mei Tanaka, Omar Haddad, Ines Moreau",
            ChannelKind::Group { members: 8 },
        )
    } else {
        ChannelRow::new("priya-sam", "Priya, Sam", ChannelKind::Group { members: 3 })
    }
}

/// Simulated arrivals and perpetual typing belong to the activity demo.
pub(crate) fn show_activity() -> bool {
    preview_is("activity")
}

/// Who is typing where, for the sidebar's rows.
pub fn sidebar_typing() -> std::collections::HashMap<SharedString, Vec<SharedString>> {
    if !show_activity() {
        return Default::default();
    }
    std::collections::HashMap::from([
        (
            "design".into(),
            vec!["Sam Okafor".into(), "Lena Fischer".into()],
        ),
        ("sam".into(), vec!["Sam Okafor".into()]),
    ])
}

/// Who is typing a reply in any preview thread.
pub fn thread_typing() -> Vec<SharedString> {
    if show_activity() {
        vec!["Sam Okafor".into()]
    } else {
        Vec::new()
    }
}

/// Two saved replies for the composer's saved replies menu.
pub fn saved_replies() -> Vec<matty_api::models::Preference> {
    vec![
        crate::saved_replies::preference(0, "Thanks, I'm on it!"),
        crate::saved_replies::preference(
            1,
            "**Standup**\n- Yesterday: \n- Today: \n- Blockers: none",
        ),
    ]
}

/// `MATTY_PREVIEW=expires`: how long after launch the shown server's
/// session expires.
pub fn expires_after() -> Option<std::time::Duration> {
    (preview_is("expires")).then(|| std::time::Duration::from_secs(30))
}

/// Whether the preview fixtures are on for this process.
pub fn enabled() -> bool {
    value().is_some_and(|value| !value.is_empty() && value != "0")
}

/// `MATTY_PREVIEW=call`: the user is in a call in #general.
/// `MATTY_PREVIEW=call-share`: and Sam shares a screen.
/// `MATTY_PREVIEW=call-ring`: Priya calls in a direct message.
/// `MATTY_PREVIEW=call-offer`: a call goes on in #general without the user.
///
/// More words, in any order and together with those: `quiet`, `two` and
/// `three` are how many talk, `many` has eight people, `long` has long
/// names, `unmuted` starts so, `notice` tells of talking while muted, and
/// with `share`, `own` has the user share from another device.
#[cfg_attr(target_family = "wasm", allow(dead_code))]
pub(crate) fn call() -> bool {
    value().is_some_and(|value| value.starts_with("call"))
}

/// Whether the call preview was asked for with `word`.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn call_mode(word: &str) -> bool {
    call() && value().is_some_and(|value| value.split('-').skip(1).any(|mode| mode == word))
}

/// How many of the previewed call's others talk.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn call_talking() -> usize {
    [("quiet", 0), ("two", 2), ("three", 3)]
        .into_iter()
        .find_map(|(word, talking)| call_mode(word).then_some(talking))
        .unwrap_or(1)
}

/// The calls of [`call`].
#[cfg(not(target_family = "wasm"))]
pub(crate) fn seed_calls(cx: &mut gpui_kit::App) {
    use matty_api::models::{CallSession, CallState};
    let Some(calls) = crate::calls::entity(cx).filter(|_| call()) else {
        return;
    };
    let names = [
        ("u-arya", "Arya"),
        ("u-priya", "Priya Nair"),
        ("u-sam", "Sam Okafor"),
        ("u-lena", "Lena Fischer"),
        ("u-noor", "Noor Haddad"),
        ("u-mateo", "Mateo Rossi"),
        ("u-aiko", "Aiko Tanaka"),
        ("u-tom", "Tom Becker"),
        ("u-ines", "Inês Duarte"),
    ];
    let long = [
        ("u-sam", "Maximiliana Konstantinopoulos-Featherstone"),
        ("u-priya", "Bartholomew Wolfeschlegelstein"),
    ];
    let long = long.into_iter().filter(|_| call_mode("long"));
    let session = |person: &str, unmuted: bool| CallSession {
        session_id: format!("s-{person}"),
        user_id: format!("u-{person}"),
        unmuted,
        raised_hand: 0,
    };
    let ringing = call_mode("ring");
    let (channel, sessions) = if ringing {
        ("priya", vec![session("priya", true)])
    } else {
        (
            "general",
            vec![
                session("sam", true),
                session("priya", true),
                session("lena", call_mode("three")),
            ]
            .into_iter()
            .chain(
                ["noor", "mateo", "aiko", "tom", "ines"]
                    .into_iter()
                    .filter(|_| call_mode("many"))
                    .map(|person| session(person, person == "aiko")),
            )
            .chain(call_mode("own").then(|| session("arya", false)))
            .collect(),
        )
    };
    let started_ago = if ringing { 2_000 } else { 754_000 };
    let mut server = matty_sync::ServerCalls {
        me: "u-arya".into(),
        config: Some(matty_api::models::CallsConfig {
            default_enabled: true,
            group_calls_allowed: true,
            enable_ringing: true,
            ..Default::default()
        }),
        ..Default::default()
    };
    server.channels.insert(
        channel.into(),
        matty_sync::ChannelCall {
            enabled: None,
            began_here: ringing,
            direct: ringing,
            call: Some(std::sync::Arc::new(CallState {
                id: "call".into(),
                start_at: jiff::Timestamp::now().as_millisecond() - started_ago,
                owner_id: sessions[0].user_id.clone(),
                host_id: sessions[0].user_id.clone(),
                sessions,
                post_id: "call-post".into(),
                screen_sharing_session_id: match (call_mode("share"), call_mode("own")) {
                    (true, true) => "s-arya".into(),
                    (true, false) => "s-sam".into(),
                    _ => String::new(),
                },
                ..CallState::default()
            })),
        },
    );
    let joined = !ringing && !call_mode("offer");
    calls.update(cx, |calls, cx| {
        calls.seed(
            server,
            names
                .into_iter()
                .chain(long)
                .map(|(id, name)| (id.into(), name.into()))
                .collect(),
            cx,
        );
        if joined {
            let general = SharedString::from(if call_mode("long") {
                "quarterly-planning-and-retrospectives"
            } else {
                "general"
            });
            calls.start_or_join(
                &crate::calls::Channel {
                    id: "general",
                    name: &general,
                    kind: "O",
                },
                cx,
            );
        }
    });
}

/// `MATTY_PREVIEW=priority` adds an urgent post asking for
/// acknowledgements and an important one to #general, picks Urgent in its
/// composer, and schedules two messages there (#220).
pub fn priority() -> bool {
    preview_is("priority")
}

/// The composer's priority under `MATTY_PREVIEW=priority`.
pub fn composer_priority() -> crate::priority::Choice {
    if priority() {
        crate::priority::Choice {
            level: crate::priority::Level::Urgent,
            ack: true,
            persistent: false,
        }
    } else {
        crate::priority::Choice::default()
    }
}

/// The scheduled messages under `MATTY_PREVIEW=priority` or `offline`: one in #general
/// tomorrow, and a reply in Jonas's design doc thread on Monday morning.
pub fn scheduled() -> std::sync::Arc<[matty_api::models::ScheduledPost]> {
    if !priority() && !preview_is("offline") {
        return std::sync::Arc::from([]);
    }
    let now = crate::clock::now();
    let presets = crate::scheduled::presets(&now, crate::settings::ClockFormat::TwentyFourHour);
    let at = |index: usize| presets.get(index).or(presets.first()).map_or(0, |p| p.at);
    std::sync::Arc::from([
        matty_api::models::ScheduledPost {
            id: "s1".into(),
            channel_id: "general".into(),
            message: "Standup notes: the Windows fix is in, release goes out after QA.".into(),
            scheduled_at: at(0),
            metadata: matty_api::models::ScheduledMetadata {
                priority: Some(matty_api::models::PostPriority {
                    priority: matty_api::models::PostPriority::IMPORTANT.into(),
                    requested_ack: true,
                    persistent_notifications: false,
                }),
            },
            ..Default::default()
        },
        matty_api::models::ScheduledPost {
            id: "s2".into(),
            channel_id: "general".into(),
            root_id: "p5".into(),
            message: "Here it is: the design doc is pinned in #design.".into(),
            scheduled_at: at(1),
            ..Default::default()
        },
    ])
}

/// The Scheduled tab's rows for [`scheduled`].
pub fn scheduled_rows() -> Vec<crate::scheduled::Row> {
    scheduled()
        .iter()
        .map(|post| crate::scheduled::Row {
            post: post.clone(),
            place: "general".into(),
            direct: false,
        })
        .collect()
}

/// A sidebar with every row state DESIGN.md §4 describes.
/// `MATTY_PREVIEW=login` shows the sign-in card at its methods step over the
/// fixtures, and `MATTY_PREVIEW=login-error` the same with a failed sign-in.
/// `add-server` is the server step of adding a second server (#206).
/// `login-sso` only offers browser providers. `login-ldap` offers AD/LDAP
/// beside passwords, `login-mfa` and
/// `login-mfa-error` show the code step, `login-server` the empty server
/// step, and `login-version` the server step
/// refusing a server below the version floor. `sso-waiting` shows the card
/// waiting for the browser after GitLab, and `sso-expired` the same after
/// the three minutes ran out.
pub fn login() -> Option<LoginModel> {
    let value = value()?;
    let methods = SignInMethods {
        sso_names: Vec::new(),
        brand: None,
        title: None,
        password: value != "login-sso",
        ldap: value == "login-ldap",
        sso: vec![SsoProvider::GitLab, SsoProvider::Google],
        forgot_password: Some("https://chat.example.com/reset_password".into()),
        sign_up: Some("https://chat.example.com/signup_user_complete".into()),
    };
    let error_at = match value.as_str() {
        "login-error" => crate::login::ErrorAt::Password,
        _ => crate::login::ErrorAt::Form,
    };
    let server = crate::login::Answered {
        name: "chat.example.com".into(),
        methods,
    };
    let at_methods = LoginStep::Methods(server.clone());
    let at_code = LoginStep::Mfa(server);
    let (step, error): (_, Option<SharedString>) = match value.as_str() {
        "login" | "login-ldap" | "login-sso" => (at_methods, None),
        "login-error" => (
            at_methods,
            Some("Wrong email, username or password.".into()),
        ),
        "login-mfa" => (at_code, None),
        "login-mfa-error" => (
            at_code,
            Some(
                "That code is not right. Enter the current code from your authenticator app."
                    .into(),
            ),
        ),
        "sso-waiting" => (at_methods.to_browser(SsoProvider::GitLab), None),
        "sso-expired" => (
            at_methods.to_browser(SsoProvider::GitLab),
            Some("Sign-in timed out: the browser did not finish within three minutes.".into()),
        ),
        "login-server" | "add-server" => (LoginStep::Server, None),
        "login-version" => {
            let old = matty_api::UnsupportedVersion {
                found: matty_api::Version::new(9, 3, 2),
                minimum: matty_api::capabilities::MINIMUM_VERSION,
            };
            (LoginStep::Server, Some(old.to_string().into()))
        }
        _ => return None,
    };
    Some(LoginModel {
        step,
        busy: false,
        error,
        error_at,
        notice: None,
        adding: value == "add-server",
    })
}

/// `MATTY_PREVIEW=thumbnails-loading` shows Lena's images before their
/// thumbnails arrive (#105).
fn thumbnails_arrived() -> bool {
    std::env::var("MATTY_PREVIEW").as_deref() != Ok("thumbnails-loading")
}

/// `MATTY_PREVIEW=offline` and `reconnecting` show the connection banner.
pub fn connection() -> crate::main_window::ConnectionState {
    use crate::main_window::ConnectionState;
    match value().as_deref() {
        Some("offline") => ConnectionState::Offline,
        Some("reconnecting") => ConnectionState::Reconnecting { attempt: 3 },
        _ => ConnectionState::Online,
    }
}

/// Messages waiting to send in the offline fixtures: Arya's last one.
pub fn queued() -> usize {
    usize::from(connection() != crate::main_window::ConnectionState::Online)
}

/// The saved servers: `MATTY_PREVIEW=servers` has three, the
/// first current (#206); the other previews have the one.
pub fn servers() -> Vec<crate::teams::Server> {
    if !preview_is("servers") {
        return vec![crate::teams::Server::new("Matty Demo").host("community.matty.example")];
    }
    vec![
        crate::teams::Server::new("Matty Community").host("community.matty.example"),
        crate::teams::Server::new("Acme Corp")
            .host("chat.acme.example")
            .mentions(4),
        crate::teams::Server::new("chat.example.org").unread(true),
    ]
}

/// What the other preview servers' caches hold, for the switcher's
/// "Search all servers" (#206), keyed by name as `servers()` keys them.
pub fn other_servers() -> Vec<crate::switcher::ServerChannels> {
    let public = |id: &str, name: &str| ChannelRow::new(id, name, ChannelKind::Public);
    let channels = |team: &str, rows: Vec<ChannelRow>| {
        rows.into_iter()
            .map(|row| (SharedString::from(team.to_owned()), row))
            .collect::<Vec<_>>()
    };
    servers()
        .into_iter()
        .filter_map(|server| {
            let channels = match server.name.as_ref() {
                "Acme Corp" => [
                    channels(
                        "Engineering",
                        vec![
                            public("acme-town-square", "town-square"),
                            public("acme-deploys", "deploys").unread().mentions(4),
                            ChannelRow::new("acme-incidents", "incidents", ChannelKind::Private),
                            public("acme-design-review", "design-review"),
                        ],
                    ),
                    channels("Sales", vec![public("acme-sales-general", "general")]),
                ]
                .concat(),
                "chat.example.org" => channels(
                    "Community",
                    vec![
                        public("example-general", "general").unread(),
                        public("example-design", "design"),
                    ],
                ),
                _ => return None,
            };
            Some(crate::switcher::ServerChannels {
                key: server.key,
                name: server.name,
                channels,
            })
        })
        .collect()
}

pub fn teams() -> Vec<Team> {
    vec![
        Team::new("matty", "Matty"),
        Team::new("design-guild", "Design Guild")
            .mentions(3)
            .icon(1),
        Team::new("open-source", "Open Source").unread(),
    ]
}

/// The preview server's open teams the user is not in, for Join a team
/// (#745).
pub fn joinable_teams() -> Vec<crate::directory::JoinableTeam> {
    let team = |id: &str, name: &str, description: &str| crate::directory::JoinableTeam {
        id: id.to_owned().into(),
        name: name.to_owned().into(),
        description: Some(description.to_owned().into()),
    };
    vec![
        team(
            "customer-success",
            "Customer Success",
            "Support rotations, escalations and customer notes",
        ),
        team(
            "platform",
            "Platform",
            "Builds, releases and the servers they run on",
        ),
        team("social", "Social", "Lunch plans, pets and weekend photos"),
    ]
}

pub fn sidebar() -> SidebarModel {
    let public = |id: &str, name: &str| ChannelRow::new(id, name, ChannelKind::Public);
    let dm = |id: &str, name: &str, presence| {
        ChannelRow::new(id, name, ChannelKind::Direct { presence }).person(format!("u-{id}"))
    };
    let preview_status = |emoji: &str, text: &str| crate::custom_status::StatusLine {
        emoji: emoji.to_owned().into(),
        text: text.to_owned().into(),
        until: None,
        duration: crate::custom_status::Duration::DontClear,
    };
    // `MATTY_PREVIEW=unreads`: the Unreads section over a channel filed
    // under Channels and a category of the user's own (#2174).
    let unreads = preview_is("unreads");
    let mut categories = preview_kinds(vec![
        Category::new(
            "favorites",
            "Favorites",
            vec![
                public("design", "design").unread().mentions(2),
                dm("priya", "Priya Nair", Presence::Online)
                    .status(preview_status("calendar", "In a meeting"))
                    .unread(),
            ],
        ),
        Category::new(
            "channels",
            "Channels",
            vec![
                public("general", "general"),
                public("town-square", "town-square").unread(),
                public("random", "random").muted(),
                ChannelRow::new("release-2026-11", "release-2026-11", ChannelKind::Private),
                if unreads {
                    public("gpui", "gpui").unread().mentions(1)
                } else {
                    public("gpui", "gpui")
                },
                // `MATTY_PREVIEW=priority`: the mention is urgent.
                ChannelRow {
                    urgent: preview_is("priority"),
                    ..public("help-desk", "help-desk").unread().mentions(1)
                },
            ],
        ),
        Category::new(
            "direct",
            "Direct messages",
            vec![
                dm("sam", "Sam Okafor", Presence::Away),
                dm("lena", "Lena Fischer", Presence::Dnd)
                    .status(preview_status("headphones", "Focusing"))
                    .unread()
                    .mentions(1),
                group_row(),
                // `MATTY_PREVIEW=ooo`: an automatic reply is on.
                dm(
                    "jonas",
                    "Jonas Weber",
                    if preview_is("ooo") {
                        Presence::OutOfOffice
                    } else {
                        Presence::Offline
                    },
                ),
            ],
        ),
    ]);
    if unreads {
        categories.push(Category {
            kind: CategoryKind::Custom,
            ..Category::new(
                "gpui-work",
                "GPUI work",
                vec![public("gpui", "gpui").unread().mentions(1)],
            )
        });
        if let Some(section) = crate::live::unreads_section(&mut categories, None) {
            categories.insert(0, section);
        }
    }
    SidebarModel {
        loading: false,
        selected: Some("general".into()),
        // What `threads()` holds; it reads the channels, so it cannot be
        // asked here.
        unread_threads: 3,
        thread_mentions: 1,
        drafts: 2,
        drafted: ["design".into()].into_iter().collect(),
        categories,
    }
}

/// The sidebar of the preview team `team` (#89): the first team's is
/// [`sidebar`]; the others have channels of their own and the same direct
/// messages, which belong to no team.
pub fn team_sidebar(team: &str) -> SidebarModel {
    let public = |id: &str, name: &str| ChannelRow::new(id, name, ChannelKind::Public);
    let channels = match team {
        "design-guild" => vec![
            public("dg-town-square", "town-square"),
            public("critique", "critique").unread().mentions(2),
            public("type-and-color", "type-and-color")
                .unread()
                .mentions(1),
            public("motion", "motion"),
        ],
        "open-source" => vec![
            public("os-town-square", "town-square"),
            public("contributors", "contributors").unread(),
            public("releases", "releases"),
        ],
        // Teams Join a team offers (#745), once joined.
        "customer-success" | "platform" | "social" => vec![
            public(&format!("{team}-town-square"), "town-square"),
            public(&format!("{team}-off-topic"), "off-topic"),
        ],
        _ => return sidebar(),
    };
    let first = sidebar();
    let direct = first
        .categories
        .iter()
        .find(|category| category.id.as_ref() == "direct")
        .cloned();
    SidebarModel {
        selected: None,
        unread_threads: 0,
        thread_mentions: 0,
        drafted: Default::default(),
        categories: preview_kinds(
            std::iter::once(Category::new("channels", "Channels", channels))
                .chain(direct)
                .collect(),
        ),
        ..first
    }
}

/// The preview team whose sidebar holds `channel_id`: the first team's
/// when it does, as for direct messages.
pub fn team_of(channel_id: &str) -> Option<SharedString> {
    let joinable = joinable_teams().into_iter().map(|team| team.id);
    teams()
        .into_iter()
        .map(|team| team.id)
        .chain(joinable)
        .find(|team| {
            team_sidebar(team).categories.iter().any(|category| {
                category
                    .rows
                    .iter()
                    .any(|row| row.id.as_ref() == channel_id)
            })
        })
}

/// Gives the preview's categories the kinds their ids name.
fn preview_kinds(mut categories: Vec<Category>) -> Vec<Category> {
    for category in &mut categories {
        category.kind = match category.id.as_ref() {
            "favorites" => CategoryKind::Favorites,
            "direct" => CategoryKind::Direct,
            _ => CategoryKind::Channels,
        };
    }
    categories
}

use crate::account::Account;
use crate::attachments::{self, AttachmentStatus, PostFile, Upload, UploadSource};
use crate::channel::{
    ChannelModel, DEFAULT_MAX_POST_SIZE, Post, PostReaction, PostStatus, ReplySummary,
};
use crate::directory::DirectoryChannel;
use crate::drafts::{Draft, DraftsModel};
use crate::profile::UserProfile;
use crate::right_pane::{ListedPost, ThreadModel};
use crate::teams::Team;
use crate::threads::{ThreadRow, ThreadsModel};
use gpui_kit::SharedString;

/// Posts for the channel with `id`, with a day divider, a continuation, a
/// mention, reactions, an edit mark and a "New messages" line.
/// The name of a fixture file, for the preview's download toast.
pub fn file_name(file_id: &str) -> Option<String> {
    sidebar()
        .rows()
        .filter_map(|row| channel(&row.id))
        .flat_map(|channel| channel.posts)
        .flat_map(|post| post.files)
        .find(|file| file.id.as_ref() == file_id)
        .map(|file| file.name.to_string())
        // The bar's file bookmark.
        .or_else(|| (file_id == "file-spec").then(|| "Matty spec.pdf".to_owned()))
}

/// The review notes' download, for its card (#151):
/// `MATTY_PREVIEW=downloading` shows it arriving, `downloaded` saved, and
/// `download-failed` failed; any other preview shows none.
pub fn downloads() -> crate::attachments::Downloads {
    use crate::attachments::{Downloads, FileDownload};
    let state = match std::env::var("MATTY_PREVIEW").ok().as_deref() {
        Some("downloading") => FileDownload::Downloading {
            received: 1_056_965,
            total: Some(2_516_582),
        },
        Some("downloaded") => {
            FileDownload::Saved(crate::main_window::download_folder(None).join("review-notes.pdf"))
        }
        Some("download-failed") => FileDownload::Failed,
        _ => return Downloads::default(),
    };
    Downloads([("f-notes".into(), state)].into_iter().collect())
}

/// Lena's notes in `gpui`: one message taller than Show more's limit.
pub(crate) const LONG_POST: &str = "Notes from trying every example on the three desktops, so nobody has to repeat it:

**Getting started**

1. Clone the examples and run `cargo run --example hello` first; it checks the toolchain.
2. The first build takes a while because it compiles the renderer; later ones are quick.
3. On Linux, install the system libraries from the README before building.
4. On Windows, use the Developer PowerShell so the linker is on the path.
5. On macOS, install the Metal toolchain from Xcode once.

**What worked everywhere**

6. Buttons, inputs and checkboxes look and behave the same on all three.
7. Keyboard focus moves in the order you would expect with Tab and Shift+Tab.
8. Text selection, copy and paste work in every text field.
9. Scrolling a long list stays smooth with a few thousand rows.
10. Window resizing reflows the layout without flicker.
11. Dark mode follows the system setting and switches live.
12. Fonts fall back sensibly when a glyph is missing.

**What needed a workaround**

13. The tray example needs a desktop with a status area on Linux.
14. Drag and drop between windows only works within one app for now.
15. The file picker opens behind the window on one older Linux desktop.
16. High contrast mode on Windows ignores two of the custom colors.
17. The menu bar example shows its menu in the window on Linux and Windows.

**Performance notes**

18. Startup is under half a second on all three test machines.
19. Memory stays flat while scrolling the long list back and forth.
20. The animation example holds a steady frame rate on battery.
21. Software rendering works but is noticeably slower; use it only for tests.

**Things to try next**

22. A settings window with a sidebar and search.
23. A chat transcript with images, reactions and threads.
24. A table with sorting, resizing and sticky headers.
25. A command palette that filters as you type.
26. Notifications that respect the system's do-not-disturb setting.

**Open questions**

27. Should the examples share one theme file, or keep their own?
28. Do we want screenshots in the README, or a short video instead?
29. Who owns keeping the examples building when the framework updates?
30. Should we add an accessibility check to each example's tests?

That's everything I found. I'll keep this updated as the examples change, so reply here if something behaves differently for you.";

/// `MATTY_PREVIEW_THREADS=<n>`: how many followed threads Threads lists.
pub fn long_threads() -> Option<usize> {
    std::env::var("MATTY_PREVIEW_THREADS").ok()?.parse().ok()
}

/// `MATTY_PREVIEW_POSTS=<n>` fills `general` with `n` posts, the fixtures
/// over and over, for scrolling a long channel (`scripts/perf-run`, #174).
pub fn long_posts() -> Option<usize> {
    std::env::var("MATTY_PREVIEW_POSTS").ok()?.parse().ok()
}

/// `MATTY_PREVIEW_SEND_MS=<n>`: a message sent in the channel stays on its
/// way for `n` milliseconds, then the server's copy takes its place under
/// its own id, as sync's does, so a send's states show without a server.
pub fn send_confirms_after() -> Option<std::time::Duration> {
    if !enabled() {
        return None;
    }
    let ms = std::env::var("MATTY_PREVIEW_SEND_MS").ok()?.parse().ok()?;
    Some(std::time::Duration::from_millis(ms))
}

/// `posts` repeated to `count`, each copy with its own ids.
fn repeat(posts: &[Post], count: usize) -> Vec<Post> {
    posts
        .iter()
        .cycle()
        .take(count)
        .enumerate()
        .map(|(index, post)| Post {
            id: format!("{}-{index}", post.id).into(),
            replies: None,
            follow_message: None,
            ..post.clone()
        })
        .collect()
}

fn button(id: &str, name: &str, style: &str) -> crate::interactive::ActionCard {
    crate::interactive::ActionCard {
        id: id.into(),
        name: name.into(),
        style: style.into(),
        ..Default::default()
    }
}

/// `card` as a menu of `options` (value, label).
fn action_menu(
    card: crate::interactive::ActionCard,
    options: &[(&str, &str)],
    default: &str,
) -> crate::interactive::ActionCard {
    crate::interactive::ActionCard {
        menu: Some(crate::interactive::ActionMenu {
            source: crate::interactive::MenuSource::Static,
            options: options
                .iter()
                .map(|(value, label)| (value.to_string().into(), label.to_string().into()))
                .collect(),
            default: default.into(),
        }),
        ..card
    }
}

/// An interactive message's buttons and menu, one of each state (#211):
/// Approve waits only in `MATTY_PREVIEW=activity` so the default demo
/// can idle without animating a spinner. Reject is turned off, Re-run is ready,
/// Promote has the integration's colour, and the region menu starts on its
/// default.
fn preview_actions() -> Vec<crate::interactive::ActionCard> {
    use crate::interactive::ActionCard;
    vec![
        ActionCard {
            pending: show_activity(),
            ..button("approve", "Deploy", "primary")
        },
        ActionCard {
            disabled: true,
            ..button("reject", "Roll back", "danger")
        },
        button("rerun", "Re-run checks", "default"),
        // An integration's own colour (gpuicn#134).
        button("promote", "Promote", "#3f51b5"),
        action_menu(
            button("region", "Pick a region", ""),
            &[
                ("eu-central-1", "Europe (Frankfurt)"),
                ("us-east-1", "US East"),
            ],
            "eu-central-1",
        ),
    ]
}

/// The buttons and menu on Build Bot's reply in its thread (#211).
fn thread_actions() -> Vec<crate::interactive::ActionCard> {
    vec![
        button("approve-2", "Approve", "primary"),
        button("cancel", "Cancel deploy", "danger"),
        action_menu(
            button("when", "When to shift", ""),
            &[("now", "Shift traffic now"), ("night", "Shift tonight")],
            "",
        ),
    ]
}

/// `MATTY_PREVIEW=sidebar` opens a narrow window with the sidebar drawer
/// out, for phone screenshots.
pub fn sidebar_open() -> bool {
    preview_is("sidebar")
}

/// `MATTY_PREVIEW=thread-actions` opens Build Bot's thread, whose replies
/// carry buttons (#211); `MATTY_PREVIEW=dialog` also opens the
/// integration's dialog over it.
pub fn start_thread() -> Option<SharedString> {
    matches!(
        value().as_deref(),
        Some("thread-actions" | "dialog" | "dialog-dates" | "dialog-steps")
    )
    .then(|| "p3b".into())
}

/// The dialog Build Bot opens from Approve under `MATTY_PREVIEW=dialog`
/// (#211): one field of each kind. `MATTY_PREVIEW=dialog-dates` opens one
/// with Mattermost 11's date, date-and-time and multiselect fields instead.
pub fn dialog() -> Option<std::sync::Arc<matty_api::models::OpenDialogRequest>> {
    let dialog = match value()?.as_str() {
        "dialog-dates" => sent_dialog(json!({
            "callback_id": "freeze-1482",
            "title": "Plan the release",
            "introduction_text": "Pick when the branch freezes and when 1482 ships.",
            "submit_label": "Plan",
            "elements": [
                {
                    "display_name": "Code freeze", "name": "freeze", "type": "date",
                    "default": "tomorrow", "min_date": "today", "max_date": "+2w",
                    "help_text": "Within the next two weeks.",
                },
                {
                    "display_name": "Ship at", "name": "ship_at", "type": "datetime",
                    "min_date": "today",
                },
                {
                    "display_name": "Regions", "name": "regions", "type": "select",
                    "multiselect": true, "default": "eu-central-1,us-east-1",
                    "options": [
                        { "text": "Frankfurt", "value": "eu-central-1" },
                        { "text": "Ireland", "value": "eu-west-1" },
                        { "text": "Mumbai", "value": "ap-south-1" },
                        { "text": "N. Virginia", "value": "us-east-1" },
                        { "text": "Oregon", "value": "us-west-2" },
                    ],
                    "help_text": "Where 1482 rolls out.",
                },
            ],
        })),
        "dialog-steps" => release_step(1, false),
        "dialog" => sent_dialog(json!({
            "callback_id": "deploy-1482",
            "title": "Approve deploy 1482",
            "introduction_text":
                "Traffic shifts to `eu-central-1` once a second person approves.",
            "submit_label": "Approve",
            "notify_on_cancel": true,
            "elements": [
                {
                    "display_name": "Reason", "name": "reason", "type": "textarea",
                    "placeholder": "What this release fixes",
                    "help_text": "Shown in the audit log.",
                    "min_length": 10, "max_length": 300,
                },
                {
                    "display_name": "Second approver", "name": "approver", "type": "select",
                    "data_source": "users", "placeholder": "Choose someone",
                    "default": person("Priya Nair").to_string(),
                },
                {
                    "display_name": "Traffic", "name": "traffic", "type": "radio",
                    "default": "now", "optional": true,
                    "options": [
                        { "text": "Shift now", "value": "now" },
                        { "text": "Shift tonight", "value": "night" },
                    ],
                },
                {
                    "display_name": "Announce", "name": "announce", "type": "bool",
                    "placeholder": "Post in ~general when it finishes",
                    "default": "true", "optional": true,
                },
            ],
        })),
        _ => return None,
    };
    Some(std::sync::Arc::new(matty_api::models::OpenDialogRequest {
        trigger_id: "preview".into(),
        url: "https://ci.example.com/dialog".into(),
        dialog,
    }))
}

/// A dialog as an integration sends it.
fn sent_dialog(sent: serde_json::Value) -> matty_api::models::Dialog {
    serde_json::from_value(sent).unwrap_or_default()
}

/// A step of the two-step dialog `MATTY_PREVIEW=dialog-steps` opens.
/// `everyone` is the second step after the reader picked "Everyone at
/// once", which the preview's refresh answers with a confirmation.
fn release_step(step: u8, everyone: bool) -> matty_api::models::Dialog {
    let mut elements = if step == 1 {
        vec![
            json!({
                "display_name": "Build", "name": "build", "type": "select", "default": "1482",
                "options": [
                    { "text": "1482 (today)", "value": "1482" },
                    { "text": "1479", "value": "1479" },
                ],
            }),
            json!({
                "display_name": "Cluster", "name": "cluster", "type": "select",
                "data_source": "dynamic",
                "data_source_url": "https://ci.example.com/clusters",
                "placeholder": "Search clusters",
                "help_text": "Step 1 of 2. CI lists the clusters as you type.",
                "optional": true,
            }),
        ]
    } else {
        vec![
            json!({
                "display_name": "Rollout", "name": "rollout", "type": "radio",
                "default": if everyone { "all" } else { "staged" },
                "options": [
                    { "text": "Staged, 10% first", "value": "staged" },
                    { "text": "Everyone at once", "value": "all" },
                ],
                "refresh": true,
            }),
            json!({
                "display_name": "Notes", "name": "notes", "type": "textarea",
                "optional": true, "help_text": "Step 2 of 2.",
            }),
        ]
    };
    if step == 2 && everyone {
        let confirm = json!({
            "display_name": "Confirm", "name": "confirm", "type": "bool",
            "placeholder": "Every user gets 1482 at once, with no canary.",
        });
        elements.insert(1, confirm);
    }
    let (title, submit) = match step {
        1 => ("Plan the release", "Next"),
        _ => ("Plan the rollout of 1482", "Plan"),
    };
    sent_dialog(json!({
        "callback_id": "release-plan",
        "title": title,
        "elements": elements,
        "submit_label": submit,
        "state": format!("step-{step}"),
        "source_url": "https://ci.example.com/dialog/form",
    }))
}

/// Under `MATTY_PREVIEW=dialog-steps` there is no integration, so the
/// preview answers the first step with the second, as a Mattermost 11
/// integration would.
pub fn dialog_answer(
    event: &crate::interactive_dialog::InteractiveDialogEvent,
) -> Option<crate::interactive_dialog::DialogChange> {
    use crate::interactive_dialog::{DialogChange, InteractiveDialogEvent};
    if !preview_is("dialog-steps") {
        return None;
    }
    let submit = match event {
        InteractiveDialogEvent::Submit(submit) => submit,
        InteractiveDialogEvent::Lookup(lookup) => {
            let clusters = [
                ("eu-central-1a", "Frankfurt A"),
                ("eu-central-1b", "Frankfurt B"),
                ("eu-west-1a", "Ireland A"),
                ("us-east-1a", "N. Virginia A"),
            ];
            let query = lookup.query.to_lowercase();
            return Some(DialogChange::Options {
                callback_id: lookup.callback_id.clone(),
                field: lookup.field.clone(),
                query: lookup.query.clone(),
                options: clusters
                    .into_iter()
                    .filter(|(_, label)| label.to_lowercase().contains(&query))
                    .map(|(value, label)| (value.into(), label.into()))
                    .collect(),
            });
        }
    };
    if submit.cancelled {
        return None;
    }
    let answer = if submit.refresh || submit.state == "step-1" {
        let everyone = submit.refresh && submit.submission.get("rollout") == Some(&json!("all"));
        matty_api::models::SubmitDialogResponse {
            kind: "form".into(),
            form: Some(Box::new(release_step(2, everyone))),
            ..Default::default()
        }
    } else {
        matty_api::models::SubmitDialogResponse::default()
    };
    Some(DialogChange::Answered {
        callback_id: submit.callback_id.clone(),
        cancelled: false,
        answer,
    })
}

/// The people the preview dialog's menu offers.
pub fn menu_sources() -> crate::interactive_dialog::MenuSources {
    let mut people: Vec<(SharedString, SharedString)> = profiles()
        .into_iter()
        .map(|profile| (person(&profile.display_name), profile.display_name))
        .collect();
    people.sort_by_key(|(_, name)| name.to_lowercase());
    crate::interactive_dialog::MenuSources {
        people,
        channels: Vec::new(),
    }
}

/// The bookmarks bar and App bindings a preview channel shows (#226):
/// links with an emoji and with an icon, and a file, in `general` and
/// `design`; nothing elsewhere.
pub fn bookmarks(
    channel_id: &str,
) -> Option<(crate::bookmarks::BookmarksModel, crate::apps::ChannelApps)> {
    use crate::bookmarks::{Bookmark, BookmarksModel, Target};
    if !enabled() || !matches!(channel_id, "general" | "design") {
        return None;
    }
    let link = |id: &str, name: &str, url: &str, emoji: Option<&str>| Bookmark {
        id: id.to_owned().into(),
        name: name.to_owned().into(),
        target: Target::Link(url.to_owned().into()),
        emoji: emoji.map(|emoji| emoji.to_owned().into()),
        icon_url: None,
    };
    let bookmarks = vec![
        link(
            "bm-handbook",
            "Team handbook",
            "https://example.com/handbook",
            Some("book"),
        ),
        link(
            "bm-roadmap",
            "Q4 roadmap",
            "https://example.com/roadmap",
            Some("world_map"),
        ),
        link(
            "bm-board",
            "Release board",
            "https://example.com/board",
            None,
        ),
        Bookmark {
            id: "bm-spec".into(),
            name: "Matty spec.pdf".into(),
            target: Target::File {
                file_id: "file-spec".into(),
                extension: "pdf".into(),
            },
            emoji: None,
            icon_url: None,
        },
    ];
    let item = |label: &str, location: &str| crate::apps::AppItem {
        app_id: "standup".into(),
        label: label.to_owned().into(),
        location: location.to_owned().into(),
        ..Default::default()
    };
    Some((
        BookmarksModel {
            channel_id: channel_id.to_owned().into(),
            bookmarks,
            can_edit: true,
        },
        crate::apps::ChannelApps {
            channel_id: channel_id.to_owned().into(),
            post_menu: vec![item("Create follow-up", "/post_menu/follow-up")],
            channel_header: vec![item("Start standup", "/channel_header/standup")],
        },
    ))
}

pub fn channel(id: &str) -> Option<ChannelModel> {
    // Another preview server's channel opens empty.
    if let Some(row) = other_servers()
        .into_iter()
        .flat_map(|server| server.channels)
        .map(|(_, row)| row)
        .find(|row| row.id.as_ref() == id)
    {
        return Some(empty_channel(row.id, row.name, row.kind, None));
    }
    let row = teams()
        .into_iter()
        .flat_map(|team| team_sidebar(&team.id).categories)
        .flat_map(|category| category.rows)
        .find(|row| row.id.as_ref() == id)?;
    let post = |id: &str, author: &str, time: &str, day: &str, body: &str| Post {
        id: id.into(),
        author: author.into(),
        author_id: person(author),
        time: hm(time),
        day: day.into(),
        date: full_date(day),
        body: body.into(),
        own_mentions: crate::links::OwnMentions {
            username: "arya".into(),
            channel_wide: true,
            groups: std::sync::Arc::from([]),
            marks: std::sync::Arc::from([]),
        },
        ..Default::default()
    };
    let reaction = |emoji: &str, count: usize, mine: bool, users: &[&str]| PostReaction {
        emoji: emoji.into(),
        count,
        mine,
        users: users.iter().map(|user| user.to_string().into()).collect(),
        usernames: vec![],
    };
    let posts = vec![
        post(
            "p1",
            "Priya Nair",
            "09:12",
            "Yesterday",
            "Morning all. The release branch is cut, so anything that is not a fix waits for next week.",
        ),
        Post {
            reactions: vec![
                reaction(
                    "👍",
                    4,
                    true,
                    &["Sam Okafor", "Lena Fischer", "Jonas Weber"],
                ),
                reaction("🚀", 2, false, &["Sam Okafor", "Priya Nair"]),
                reaction(
                    ":shipit:",
                    3,
                    false,
                    &["Lena Fischer", "Priya Nair", "Jonas Weber"],
                ),
            ],
            replies: Some(ReplySummary {
                count: 1,
                last_time: hm("10:02"),
                last_day: "Today".into(),
                last_at: 0,
                participants: vec!["Lena Fischer".into()],
                participant_ids: vec![person("Lena Fischer")],
                following: false,
                unread_replies: 1,
                unread_mentions: 0,
            }),
            ..post(
                "p2",
                "Sam Okafor",
                "09:14",
                "Yesterday",
                "Thanks! Notes are in ~release-2026-11, and the checklist is pinned there. \
                 Only took ~12 years. :shipit:",
            )
        },
        Post {
            continues: true,
            // A page with no site name and no image (a blank row topped
            // its card before gpuicn 0.11.4).
            embeds: vec![crate::embeds::Embed::Link(crate::embeds::LinkCard {
                url: "https://example.com/".into(),
                site_name: "".into(),
                title: "Example Domain".into(),
                description:
                    "This domain is for use in documentation examples without needing permission."
                        .into(),
                image: None,
            })],
            ..post(
                "p3",
                "Sam Okafor",
                "09:15",
                "Yesterday",
                "One more thing: the macOS build now needs `MATTY_PREVIEW=1` to show sample data, nothing else changed. Docs: https://example.com/",
            )
        },
        Post {
            embeds: vec![crate::embeds::Embed::Attachment(
                crate::embeds::AttachmentCard {
                    color: "good".into(),
                    author: "GitHub Actions".into(),
                    title: "Build 1482 passed".into(),
                    title_link: "https://github.com/karyalabs/matty/actions".into(),
                    text: "All checks are green on `release-2026-11`.".into(),
                    fields: vec![
                        crate::embeds::AttachmentFieldCard {
                            title: "Branch".into(),
                            value: "release-2026-11".into(),
                            short: true,
                        },
                        crate::embeds::AttachmentFieldCard {
                            title: "Duration".into(),
                            value: "6 min 12 s".into(),
                            short: true,
                        },
                    ],
                    footer: "matty / ci.yml".into(),
                    actions: preview_actions(),
                    ..Default::default()
                },
            )],
            webhook: Some(crate::webhooks::Webhook::default()),
            ..post("p3b", "Build Bot", "09:20", "Yesterday", "")
        },
        // Build Bot's answer to Approve, which only the viewer sees (#211).
        Post {
            status: PostStatus::Ephemeral,
            ..post(
                "p3e",
                "Build Bot",
                "09:21",
                "Yesterday",
                "Deploy to **eu-central-1** approved. I'll post here when it finishes.",
            )
        },
        Post {
            embeds: vec![crate::embeds::Embed::Link(crate::embeds::LinkCard {
                url: "https://github.com/karyalabs/matty/releases".into(),
                site_name: "GitHub".into(),
                title: "Releases · karyalabs/matty".into(),
                description: "A native desktop client for Mattermost, built with GPUI.".into(),
                image: Some(crate::embeds::EmbedImage {
                    url: "https://opengraph.githubassets.com/matty/releases".into(),
                    width: 600,
                    height: 315,
                    loaded: Some(attachments::png(include_bytes!(
                        "../assets/preview/og-releases.png"
                    ))),
                }),
            })],
            ..post(
                "p3c",
                "Sam Okafor",
                "09:22",
                "Yesterday",
                "Release notes draft: https://github.com/karyalabs/matty/releases",
            )
        },
        Post {
            edited: true,
            pinned: true,
            ..post(
                "p4",
                "Lena Fischer",
                "16:40",
                "Yesterday",
                "Reviewed the sidebar PR. Two small comments on **unread** weights, otherwise good to merge.",
            )
        },
        Post {
            embeds: vec![crate::embeds::Embed::Image(crate::embeds::EmbedImage {
                url: "https://matty.example.com/shots/sidebar-unread.png".into(),
                width: 640,
                height: 400,
                loaded: Some(attachments::png(include_bytes!(
                    "../assets/preview/mockup.png"
                ))),
            })],
            continues: true,
            ..post(
                "p4b",
                "Lena Fischer",
                "16:41",
                "Yesterday",
                "For reference, how it looks here: https://matty.example.com/shots/sidebar-unread.png",
            )
        },
        Post {
            replies: Some(ReplySummary {
                count: 3,
                last_time: hm("08:13"),
                last_day: "Today".into(),
                last_at: 0,
                participants: vec!["Arya".into(), "Jonas Weber".into()],
                participant_ids: vec![person("Arya"), person("Jonas Weber")],
                following: true,
                unread_replies: 0,
                unread_mentions: 0,
            }),
            ..post(
                "p5",
                "Jonas Weber",
                "08:02",
                "Today",
                "Does anyone have the link to the design doc? I only find the plan.",
            )
        },
        Post {
            mine: true,
            saved: true,
            ..post(
                "p5b",
                "Arya",
                "08:03",
                "Today",
                "It is in the repo under docs, one sec.",
            )
        },
        Post {
            mentions_me: true,
            reactions: vec![
                reaction("🙏", 1, false, &["Priya Nair"]),
                reaction("👍", 2, true, &["Arya", "Sam Okafor"]),
            ],
            replies: Some(ReplySummary {
                count: 2,
                last_time: hm("08:12"),
                last_day: "Today".into(),
                last_at: 0,
                participants: vec!["Sam Okafor".into()],
                participant_ids: vec![person("Sam Okafor")],
                following: true,
                unread_replies: 0,
                unread_mentions: 0,
            }),
            ..post(
                "p6",
                "Priya Nair",
                "08:05",
                "Today",
                "@arya @sam.okafor could you take a look at the title bar on Windows when you get a minute? The controls overlap the switcher at 480px wide.",
            )
        },
        Post {
            continues: true,
            ..post(
                "p7",
                "Priya Nair",
                "08:06",
                "Today",
                "Here is the doc Jonas asked for: [DESIGN.md](https://github.com/karyalabs/matty/blob/master/docs/DESIGN.md)",
            )
        },
        post(
            "p8",
            "Sam Okafor",
            "08:31",
            "Today",
            "On it. Code blocks render like this now:\n\n```rust\nlet theme = UiTheme::read(cx);\n```",
        ),
    ];
    let mut posts = posts;
    posts.push(Post {
        files: vec![
            PostFile {
                id: "f-mockup".into(),
                name: "sidebar-mockup.png".into(),
                size: 48_312,
                preview: thumbnails_arrived().then(|| {
                    UploadSource::Image(attachments::png(include_bytes!(
                        "../assets/preview/mockup.png"
                    )))
                }),
                width: 640,
                height: 400,
                missing: false,
            },
            PostFile {
                id: "f-mockup-dark".into(),
                name: "sidebar-mockup-dark.png".into(),
                size: 51_904,
                preview: thumbnails_arrived().then(|| {
                    UploadSource::Image(attachments::png(include_bytes!(
                        "../assets/preview/mockup-dark.png"
                    )))
                }),
                width: 640,
                height: 400,
                missing: false,
            },
            PostFile {
                id: "f-notes".into(),
                name: "review-notes.pdf".into(),
                size: 2_516_582,
                ..Default::default()
            },
            // A name too long for its card, which shows it whole on hover.
            PostFile {
                id: "f-checklist".into(),
                name: "Sidebar review checklist for the design guild, with open questions.pdf"
                    .into(),
                size: 184_320,
                ..Default::default()
            },
        ],
        ..post(
            "p8b",
            "Lena Fischer",
            "08:33",
            "Today",
            "Sidebar mockups for the review, light and dark, and my notes.",
        )
    });
    if queued() > 0 {
        posts.push(Post {
            mine: true,
            status: PostStatus::Pending,
            ..post(
                "p8c",
                "Arya",
                "08:38",
                "Today",
                "Pushing the title bar fix now.",
            )
        });
    }
    if priority() {
        let ack = |name: &str| crate::priority::Ack {
            user_id: person(name),
            name: name.into(),
        };
        posts.push(Post {
            mentions_me: true,
            priority: Some(crate::priority::Shown {
                level: crate::priority::Level::Urgent,
                requested_ack: true,
                persistent: true,
                acks: vec![ack("Sam Okafor"), ack("Lena Fischer")],
                mine: None,
                waiting: Vec::new(),
            }),
            ..post(
                "p8d",
                "Priya Nair",
                "08:36",
                "Today",
                "@arya the release build is failing on Windows. Can you confirm you've seen this before standup?",
            )
        });
        posts.push(Post {
            priority: Some(crate::priority::Shown {
                level: crate::priority::Level::Important,
                ..Default::default()
            }),
            ..post(
                "p8e",
                "Jonas Weber",
                "08:37",
                "Today",
                "Reminder: the code freeze starts at 17:00 today.",
            )
        });
        // The author sees who has not acknowledged yet (#1756).
        posts.push(Post {
            mine: true,
            priority: Some(crate::priority::Shown {
                level: crate::priority::Level::Important,
                requested_ack: true,
                acks: vec![ack("Sam Okafor")],
                waiting: vec!["Lena Fischer".into(), "Priya Nair".into()],
                ..Default::default()
            }),
            ..post(
                "p8f",
                "Arya",
                "08:39",
                "Today",
                "@sam @lena @priya please read the release plan before the freeze.",
            )
        });
    }
    if id == "design" {
        posts.push(Post {
            mentions_me: true,
            ..post(
                "p4m",
                "Lena Fischer",
                "09:48",
                "Today",
                "@arya the icon set is in; can you check the dark variants before I close #72?",
            )
        });
    }
    // Keep the retry journey available without starting every demo in error.
    if id == "general" && preview_is("failures") {
        posts.push(Post {
            mine: true,
            status: PostStatus::Failed,
            ..post(
                "p9",
                "Arya",
                "08:40",
                "Today",
                "Also: who owns the Windows build this week?",
            )
        });
        // A second one shows "Retry all" (#1882).
        posts.push(Post {
            mine: true,
            status: PostStatus::Failed,
            ..post(
                "p9b",
                "Arya",
                "08:41",
                "Today",
                "And the release notes, once it's done.",
            )
        });
    }
    #[cfg(not(target_family = "wasm"))]
    if id == "general" && call() {
        let now = jiff::Timestamp::now().as_millisecond();
        let card = |id: &str, started_at: i64, ended_at: i64| crate::calls::CallPost {
            post_id: id.to_owned().into(),
            channel_id: "general".into(),
            started_at,
            ended_at,
        };
        posts.push(Post {
            call: Some(card("call-over", now - 90_000_000, now - 88_753_000)),
            ..post(
                "call-over",
                "Lena Fischer",
                "09:50",
                "Today",
                "Lena Fischer started a call",
            )
        });
        posts.push(Post {
            call: Some(card("call-post", now - 754_000, 0)),
            ..post(
                "call-post",
                "Sam Okafor",
                "10:02",
                "Today",
                "Sam Okafor started a call",
            )
        });
    }
    let direct = matches!(row.kind, ChannelKind::Direct { .. });
    // #town-square runs sync's own transcript over server posts, so it
    // shows what system and plugin posts become (#104).
    let (posts, loading, first_unread) = match id {
        "town-square" => (activity(&row), false, None),
        "gpui" if preview_is("loading") => (vec![], true, None),
        // A post long enough to collapse behind Show more.
        "gpui" => (
            vec![
                post(
                    "gpui-intro",
                    "Sam Okafor",
                    "09:00",
                    "Today",
                    "The new GPUI examples are ready to try.",
                ),
                post("gpui-notes", "Lena Fischer", "09:20", "Today", LONG_POST),
            ],
            false,
            None,
        ),
        "priya-sam" => (
            vec![
                post(
                    "group-review",
                    "Priya Nair",
                    "09:05",
                    "Today",
                    "Can we review the release notes together?",
                ),
                post(
                    "group-reply",
                    "Sam Okafor",
                    "09:06",
                    "Today",
                    "I'll bring the checklist.",
                ),
            ],
            false,
            None,
        ),
        _ if direct => {
            let (question, answer) = match id {
                "priya" => ("Can we move our check-in?", "Yes, I'm free after lunch."),
                "jonas" => (
                    "Did the support ticket come through?",
                    "Yes, I'll follow up this afternoon.",
                ),
                "lena" => (
                    "Are the icons ready?",
                    "@arya I just sent the dark variants.",
                ),
                _ => (
                    "Do you have time for a quick call?",
                    "Sure, let's talk at ten.",
                ),
            };
            let posts = vec![
                Post {
                    mine: true,
                    ..post(
                        &format!("{id}-question"),
                        "Arya",
                        "09:12",
                        "Today",
                        question,
                    )
                },
                Post {
                    mentions_me: row.mentions > 0,
                    ..post(&format!("{id}-answer"), &row.name, "09:15", "Today", answer)
                },
            ];
            (posts, false, row.unread.then_some(1))
        }
        "release-2026-11" => (vec![], false, None),
        "general" if long_posts().is_some() => {
            (repeat(&posts, long_posts().unwrap_or(0)), false, None)
        }
        "general" if preview_is("1") => (posts, false, None),
        _ => (posts, false, Some(7)),
    };
    Some(ChannelModel {
        // `MATTY_PREVIEW=offline` shows the empty channel as not saved here.
        offline: connection() == crate::main_window::ConnectionState::Offline, // `MATTY_PREVIEW=banner` licenses banners, with one on general.
        banner: (preview_is("banner")).then(|| {
            if id == "general" {
                matty_api::models::ChannelBanner {
                    enabled: true,
                    text: "Release freeze until Friday: ask in #release before merging".into(),
                    background_color: "#1c58d9".into(),
                }
            } else {
                Default::default()
            }
        }),
        id: row.id.clone(),
        name: row.name.clone(),
        kind: row.kind.clone(),
        header: match id {
            "general" => Some("Announcements and anything that does not fit elsewhere".into()),
            "town-square" => Some("Company-wide chat. Be kind, stay on topic.".into()),
            _ => None,
        },
        members: match row.kind {
            ChannelKind::Direct { .. } => 2,
            ChannelKind::Group { members } => members,
            _ => 42,
        },
        pinned: posts.iter().filter(|post| post.pinned).count(), // A channel with guests says so in its header.
        guests: if id == "general" { 2 } else { 0 },
        favorite: id == "design",
        muted: id == "random",
        purpose: (id == "release-2026-11").then(|| {
            "Everything about shipping the November release: checklist, blockers, go/no-go.".into()
        }),
        person: row.person.as_ref().and_then(|person| {
            profiles()
                .into_iter()
                .find(|profile| &profile.user_id == person)
                .map(Box::new)
        }),
        loading,
        posts,
        first_unread, // A short limit on one channel shows the counter without a novel.
        max_post_size: if id == "help-desk" {
            200
        } else {
            DEFAULT_MAX_POST_SIZE
        }, // The private release channel is one the user only belongs to:
        // its roles grant neither admin nor member management (#208).
        // A private channel the user only belongs to.
        rights: if id == "release-2026-11" {
            crate::channel::ChannelRights::NONE
        } else {
            crate::channel::ChannelRights {
                banner: preview_is("banner"),
                // `MATTY_PREVIEW=unshared`: direct messages share no team
                // where the server keeps them within teams.
                no_shared_team: preview_is("unshared")
                    && matches!(row.kind, ChannelKind::Direct { .. }),
                ..Default::default()
            }
        },
        delete_others: true,
        admins: if direct {
            vec![]
        } else {
            vec!["u-priya".into()]
        },
        profiles: profiles()
            .into_iter()
            .filter(|profile| match row.kind {
                ChannelKind::Direct { .. } => {
                    profile.username == "arya" || row.person.as_ref() == Some(&profile.user_id)
                }
                ChannelKind::Group { .. } => {
                    matches!(profile.username.as_ref(), "arya" | "priya" | "sam")
                }
                _ => true,
            })
            .collect(),
        typing: match id {
            _ if !show_activity() => vec![],
            "general" => vec!["Priya Nair".into()],
            "design" => vec!["Sam Okafor".into(), "Lena Fischer".into()],
            _ => vec![],
        },
        ..Default::default()
    })
}

/// #town-square's posts as the server sends them, through
/// `transcript::channel_model`: people joining around a few messages, a
/// header change, and a poll from a plugin Matty does not draw (#104).
fn activity(row: &ChannelRow) -> Vec<Post> {
    use matty_api::models::{Post as ApiPost, User};
    use std::collections::HashMap;
    let people = [
        ("priya", "Priya", "Nair"),
        ("sam", "Sam", "Okafor"),
        ("lena", "Lena", "Fischer"),
        ("jonas", "Jonas", "Weber"),
        ("mei", "Mei", "Tanaka"),
        ("tomas", "Tomás", "Silva"),
        ("ola", "Ola", "Berg"),
    ];
    let users: HashMap<String, User> = people
        .iter()
        .map(|(id, first, last)| {
            let user = User {
                id: (*id).into(),
                username: (*id).into(),
                first_name: (*first).into(),
                last_name: (*last).into(),
                ..User::default()
            };
            ((*id).to_string(), user)
        })
        .collect();
    // 2026-11-04, minutes after 08:00 UTC; "now" is noon that day.
    let at = |minute: i64| 1_793_779_200_000 + minute * 60_000;
    let post = |id: &str, user: &str, minute: i64, kind: &str, message: &str| ApiPost {
        id: id.into(),
        user_id: user.into(),
        create_at: at(minute),
        kind: kind.into(),
        message: message.into(),
        ..ApiPost::default()
    };
    let user = |id: &str| User {
        id: id.into(),
        ..User::default()
    };
    let reply = |post: ApiPost, root: &str| ApiPost {
        root_id: root.into(),
        ..post
    };
    let mut header = post("t6", "priya", 12, "system_header_change", "");
    header.props = [
        ("old_header", "Company-wide chat"),
        ("new_header", "Company-wide chat. Be kind, stay on topic."),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), serde_json::Value::from(value)))
    .collect();
    let posts = [
        ApiPost {
            reply_count: 1,
            last_reply_at: at(32),
            participants: vec![user("tomas")],
            ..post(
                "t1",
                "priya",
                0,
                "",
                "Welcome to town-square! Say hi when you get a minute.",
            )
        },
        post("t2", "sam", 1, "system_join_channel", ""),
        post("t2b", "lena", 2, "system_join_channel", ""),
        post("t2c", "jonas", 3, "system_join_channel", ""),
        post("t2d", "mei", 4, "system_join_channel", ""),
        post("t2e", "tomas", 5, "system_join_channel", ""),
        post("t2f", "ola", 6, "system_leave_channel", ""),
        post("t3", "sam", 10, "", "Hi all, Sam from the desktop team."),
        post("t4", "sam", 11, "", "Glad to be here."),
        header,
        // Replies (#123): with collapsed reply threads on they leave the
        // channel and their roots get the reply footer; with
        // `MATTY_PREVIEW=crt-off` they show inline.
        ApiPost {
            reply_count: 2,
            last_reply_at: at(21),
            participants: vec![user("jonas"), user("lena")],
            ..post("t7", "sam", 13, "", "Is lunch at 12 today?")
        },
        post(
            "t8",
            "lena",
            15,
            "custom_matterpoll",
            "Lunch: pizza or ramen?",
        ),
        reply(post("t9", "jonas", 20, "", "Ramen, obviously."), "t7"),
        reply(
            post("t10", "lena", 21, "", "Ramen it is. I'll book for six."),
            "t7",
        ),
        post("t11", "mei", 30, "", "Has anyone seen the new desk plan?"),
        reply(
            post(
                "t12",
                "tomas",
                32,
                "",
                "Hi Priya! Tomas from support, glad to be here.",
            ),
            "t1",
        ),
    ];
    let keys = matty_notify::MentionKeys::username("arya");
    let saved = std::collections::HashSet::new();
    let zone = jiff::tz::TimeZone::UTC;
    let viewer = crate::transcript::Viewer {
        user_id: "arya",
        keys: &keys,
        saved: &saved,
        zone: &zone,
        now: jiff::Timestamp::from_second(1_793_793_600).unwrap_or(jiff::Timestamp::UNIX_EPOCH),
        link_previews: true,
        collapsed_threads: !preview_is("crt-off"),
        names: crate::settings::NameFormat::default(),
        join_leave: true,
        guest_tags: true,
    };
    crate::transcript::channel_model(row, Some(&posts), &users, &viewer, None, &[]).posts
}

fn listed(channel_id: &str, post_id: &str) -> Option<ListedPost> {
    let channel = channel(channel_id)?;
    let post = channel
        .posts
        .iter()
        .find(|post| post.id.as_ref() == post_id)?;
    Some(listed_in(&channel, post))
}

fn listed_in(channel: &ChannelModel, post: &Post) -> ListedPost {
    ListedPost {
        channel_id: channel.id.clone(),
        channel_name: channel.name.clone(),
        plain_name: SharedString::default(),
        post: post.clone(),
    }
}

pub fn search_hints() -> crate::right_pane::SearchHints {
    crate::right_pane::SearchHints {
        people: profiles()
            .into_iter()
            .map(|p| (p.username, p.display_name, p.user_id))
            .collect(),
        channels: sidebar()
            .categories
            .into_iter()
            .flat_map(|c| c.rows)
            .filter(|row| !row.kind.is_direct())
            .map(|row| (row.name.clone(), row.name))
            .collect(),
        // Fixture posts have no timestamps.
        today: None,
    }
}

/// Message search over the fixtures: every word must appear in the body,
/// `from:` matches the author and `in:` the channel, case-insensitively.
/// Newest first, as the server returns them.
pub fn search(query: &str) -> Vec<ListedPost> {
    let mut words = Vec::new();
    let mut from = None;
    let mut within = None;
    for token in query.split_whitespace() {
        let token = token.to_lowercase();
        if let Some(name) = token.strip_prefix("from:") {
            from = Some(name.trim_start_matches('@').to_string());
        } else if let Some(name) = token.strip_prefix("in:") {
            within = Some(name.trim_start_matches(['#', '~']).to_string());
        } else {
            words.push(
                token
                    .trim_matches(['"', '\u{201c}', '\u{201d}'])
                    .to_string(),
            );
        }
    }
    let ids: Vec<gpui_kit::SharedString> = sidebar().rows().map(|row| row.id.clone()).collect();
    let mut results = Vec::new();
    for id in ids {
        let Some(channel) = channel(&id) else {
            continue;
        };
        if within
            .as_ref()
            .is_some_and(|name| !channel.name.to_lowercase().contains(name))
        {
            continue;
        }
        for post in channel.posts.iter().rev() {
            let author = post.author.to_lowercase();
            if from.as_ref().is_some_and(|name| !author.contains(name)) {
                continue;
            }
            let body = post.body.to_lowercase();
            // The fixtures reuse posts across channels; list each once.
            let seen = results
                .iter()
                .any(|found: &ListedPost| found.post.id == post.id);
            if !seen && words.iter().all(|word| body.contains(word)) {
                results.push(listed_in(&channel, post));
            }
        }
    }
    results
}

/// The channel's pinned posts, newest first.
pub fn pinned(channel: &ChannelModel) -> Vec<ListedPost> {
    channel
        .posts
        .iter()
        .rev()
        .filter(|post| post.pinned)
        .map(|post| listed_in(channel, post))
        .collect()
}

/// The channel's shared files, newest first (#208).
pub fn channel_files(channel: &ChannelModel) -> Vec<crate::right_pane::FoundFile> {
    channel
        .posts
        .iter()
        .rev()
        .flat_map(|post| {
            post.files.iter().map(|file| crate::right_pane::FoundFile {
                file: file.clone(),
                channel_id: channel.id.clone(),
                channel_name: channel.name.clone(),
                direct: channel.kind.is_direct(),
                post_id: post.id.clone(),
                author: post.author.clone(),
                day: post.day.clone(),
            })
        })
        .collect()
}

/// The user's saved posts across channels, newest first.
pub fn saved() -> Vec<ListedPost> {
    [listed("general", "p5b"), listed("design", "p4")]
        .into_iter()
        .flatten()
        .collect()
}

/// Posts that mention the user, newest first.
pub fn mentions() -> Vec<ListedPost> {
    // Jump needs the channel's actual post. The date filter compares
    // timestamps with local midnight, even in the demo.
    let now = crate::clock::now();
    [listed("design", "p4m"), listed("general", "p6")]
        .into_iter()
        .flatten()
        .map(|mut item| {
            let minutes = item.post.time;
            let at = now
                .date()
                .at((minutes / 60) as i8, (minutes % 60) as i8, 0, 0);
            item.post.created_ms = at
                .to_zoned(now.time_zone().clone())
                .unwrap_or_else(|_| now.clone())
                .timestamp()
                .as_millisecond();
            item
        })
        .collect()
}

/// "08:02" as minutes since midnight, so fixtures read like a clock.
/// The fixtures' tooltip date for a day label, as if today were
/// Wednesday, November 4, 2026.
fn full_date(day: &str) -> SharedString {
    match day {
        "Today" => "Wednesday, November 4, 2026".into(),
        "Yesterday" => "Tuesday, November 3, 2026".into(),
        other => format!("{other}, 2026").into(),
    }
}

fn hm(time: &str) -> u16 {
    let (hour, minute) = time.split_once(':').expect("HH:MM");
    hour.parse::<u16>().expect("hour") * 60 + minute.parse::<u16>().expect("minute")
}

/// The signed-in user, for the account menu.
/// Posts that arrive in #general twelve seconds after it opens, to show
/// the live path and the "N new messages" pill.
pub fn incoming(channel_id: &str) -> Vec<Post> {
    if channel_id != "general" {
        return vec![];
    }
    let post = |id: &str, author: &str, time: &str, body: &str| Post {
        id: id.into(),
        author: author.into(),
        author_id: person(author),
        time: hm(time),
        day: "Today".into(),
        date: full_date("Today"),
        body: body.into(),
        ..Default::default()
    };
    vec![
        post("p10", "Jonas Weber", "08:41", "Found it, thanks!"),
        post(
            "p11",
            "Priya Nair",
            "08:42",
            "Merging the sidebar PR now; the title bar fix can follow in its own PR.",
        ),
    ]
}

/// The team's public channels for Browse: the sidebar's plus five more.
pub fn directory() -> Vec<DirectoryChannel> {
    let joined: Vec<SharedString> = sidebar()
        .categories
        .into_iter()
        .flat_map(|category| category.rows)
        .filter(|row| row.kind == ChannelKind::Public)
        .map(|row| row.id)
        .collect();
    let entry = |id: &str, name: &str, purpose: Option<&str>, members: usize| DirectoryChannel {
        id: id.into(),
        name: name.into(),
        purpose: purpose.map(Into::into),
        members,
        joined: joined.iter().any(|j| j.as_ref() == id),
        handle: id.into(),
        ..Default::default()
    };
    vec![
        entry(
            "announcements",
            "announcements",
            Some("Company-wide news; read-only for most people."),
            120,
        ),
        entry(
            "design",
            "design",
            Some("Mockups, reviews and the design system."),
            18,
        ),
        entry(
            "dev-rust",
            "dev-rust",
            Some("Rust questions, crate picks and clippy fights."),
            38,
        ),
        entry(
            "general",
            "general",
            Some("Announcements and anything that does not fit elsewhere"),
            42,
        ),
        entry("gpui", "gpui", None, 11),
        entry(
            "help-desk",
            "help-desk",
            Some("Ask IT about laptops, accounts and access."),
            42,
        ),
        entry(
            "hiring",
            "hiring",
            Some("Open roles and interview loops."),
            12,
        ),
        entry(
            "off-topic",
            "off-topic",
            Some("Pets, food, weekend plans."),
            77,
        ),
        entry("random", "random", None, 40),
        entry("town-square", "town-square", None, 42),
        entry(
            "ux-research",
            "ux-research",
            Some("Interview notes and study plans."),
            9,
        ),
    ]
}

/// An empty channel for one just joined from Browse.
pub fn joined_channel(channel: &DirectoryChannel) -> ChannelModel {
    let mut model = empty_channel(
        channel.id.clone(),
        channel.name.clone(),
        ChannelKind::Public,
        channel.purpose.clone(),
    );
    model.members = channel.members;
    model
}

/// A channel with nothing in it yet: just created, or a new direct message.
pub fn empty_channel(
    id: SharedString,
    name: SharedString,
    kind: ChannelKind,
    purpose: Option<SharedString>,
) -> ChannelModel {
    let members = match kind {
        ChannelKind::Direct { .. } => 2,
        ChannelKind::Group { members } => members,
        _ => 1,
    };
    ChannelModel {
        id,
        name,
        kind,
        members,
        purpose,
        max_post_size: DEFAULT_MAX_POST_SIZE,
        delete_others: true,
        profiles: profiles(),
        ..Default::default()
    }
}

/// A file on this computer in the tray.
fn upload(id: &'static str, name: &'static str, size: u64, status: AttachmentStatus) -> Upload {
    Upload {
        id: id.into(),
        name: name.into(),
        size,
        source: UploadSource::Path(name.into()),
        status,
        queued: false,
    }
}

/// What the composer tray shows after Attach: a thumbnail, a file still
/// uploading and one that failed; offline, all three queued.
pub fn uploads() -> Vec<Upload> {
    let mut mockup = Upload::from_image(
        "u-mockup",
        attachments::png(include_bytes!("../assets/preview/mockup.png")),
    )
    .ready(48_312);
    mockup.name = "sidebar-mockup.png".into();
    let mut dark = Upload::from_image(
        "u-mockup-dark",
        attachments::png(include_bytes!("../assets/preview/mockup-dark.png")),
    )
    .ready(47_104);
    dark.name = "sidebar-mockup-dark.png".into();
    let uploads = vec![
        mockup,
        dark,
        upload(
            "u-notes",
            "release-notes.pdf",
            2_516_582,
            AttachmentStatus::Uploading(0.6),
        ),
        upload(
            "u-log",
            "matty-2026-11-03.log",
            918_000,
            AttachmentStatus::Failed,
        ),
    ];
    // `MATTY_PREVIEW=offline`: each file waits for the connection (#194).
    if connection() == crate::main_window::ConnectionState::Offline {
        uploads.into_iter().map(Upload::queued).collect()
    } else {
        uploads
    }
}

/// The file "Add a file…" picks in the preview's bookmarks bar (#226).
pub fn bookmark_file() -> Upload {
    upload(
        "bookmark-file",
        "Q4 planning.pdf",
        1_258_291,
        AttachmentStatus::Ready,
    )
}

/// A screen recording over the default 100 MB limit, which the tray
/// refuses when the fixtures go in.
pub fn oversize_upload() -> Upload {
    upload(
        "u-recording",
        "screen-recording.mov",
        251_658_240,
        AttachmentStatus::Uploading(0.),
    )
}

/// `MATTY_PREVIEW=empty-file`: an empty file comes along with Attach, so
/// the tray says it was added anyway.
pub fn empty_upload() -> Option<Upload> {
    (std::env::var("MATTY_PREVIEW").as_deref() == Ok("empty-file"))
        .then(|| upload("u-blank", "todo.txt", 0, AttachmentStatus::Uploading(0.)))
}

/// The preview user's notification preferences, with two keywords.
/// A link preview for a draft's link: GitHub links have one, others none.
pub fn link_card(url: &str) -> Option<crate::embeds::LinkCard> {
    url.starts_with("https://github.com/")
        .then(|| crate::embeds::LinkCard {
            url: url.to_owned().into(),
            site_name: "GitHub".into(),
            title: "karyalabs/matty: A native Mattermost client".into(),
            description: "Fast, keyboard-first and offline-friendly, built with GPUI.".into(),
            image: None,
        })
}

pub fn notify_props() -> std::collections::HashMap<String, String> {
    [
        ("desktop", "mention"),
        ("mention_keys", "arya,@arya,release,design review"),
        ("highlight_keys", "incident"),
    ]
    .into_iter()
    .map(|(key, value)| (key.to_string(), value.to_string()))
    .collect()
}

/// What each preview server says about its build, for About Matty.
pub fn about() -> Vec<crate::about::ServerAbout> {
    servers()
        .into_iter()
        .enumerate()
        .map(|(index, server)| crate::about::ServerAbout {
            site: server.name.clone(),
            server: format!("https://{}", server.host).into(),
            version: ["10.11.4", "10.5.14", "9.11.18"][index % 3].into(),
            enterprise: index == 1,
            build_number: Some(["17004261127", "15824790385", "12783469120"][index % 3].into()),
            build_date: Some("Tue Nov 18 2025 14:02:31 UTC".into()),
            build_hash: Some(["4fe2c7a19d", "a06b3e58c2", "7c9d0e1f35"][index % 3].into()),
            plan: (index == 1).then(|| "professional".into()),
            licensed_to: (index == 1).then(|| "Acme Corp".into()),
        })
        .collect()
}

pub fn account() -> Account {
    Account {
        user_id: "u-arya".into(),
        display_name: "Arya".into(),
        username: "arya".into(),
        presence: Presence::Online,
        // `MATTY_PREVIEW=status`: a status with its emoji, as the footer
        // shows it (#2175).
        status: (preview_is("status")).then(|| crate::custom_status::StatusLine {
            emoji: "headphones".into(),
            text: "Focusing".into(),
            until: None,
            duration: crate::custom_status::Duration::DontClear,
        }),
        dnd_end: None,
    }
}

/// A fixture person's user id from their display name: `u-` and the first
/// name, as in [`profiles`]. Bots and strangers get none.
fn person(name: &str) -> SharedString {
    let first = name.split(' ').next().unwrap_or_default().to_lowercase();
    if profiles()
        .iter()
        .any(|profile| profile.username.as_ref() == first)
    {
        format!("u-{first}").into()
    } else {
        SharedString::default()
    }
}

/// Profile pictures for the fixture people. Jonas has none, so his
/// avatar shows the initials as it does when a picture fails to load.
pub fn avatars() -> crate::avatars::Avatars {
    let avatars = crate::avatars::Avatars::default();
    let pictures: [(&str, &[u8]); 4] = [
        (
            "u-priya",
            include_bytes!("../assets/preview/avatar-priya.png"),
        ),
        ("u-sam", include_bytes!("../assets/preview/avatar-sam.png")),
        (
            "u-lena",
            include_bytes!("../assets/preview/avatar-lena.png"),
        ),
        (
            "u-arya",
            include_bytes!("../assets/preview/avatar-arya.png"),
        ),
    ];
    for (user_id, bytes) in pictures {
        if let Some(picture) = crate::avatars::picture(bytes, "image/png") {
            avatars.insert(user_id, picture);
        }
    }
    avatars
}

/// The fixtures' custom emoji (`:shipit:`) and team icon (Design Guild),
/// as sync would hand them over (#153), and their channels' names, which
/// `~name` mentions link to.
pub fn share_pictures(cx: &mut gpui_kit::App) {
    let names = crate::links::ChannelNames::default();
    names.set(
        sidebar()
            .categories
            .iter()
            .flat_map(|category| &category.rows)
            .filter(|row| !row.kind.is_direct())
            .map(|row| (row.id.to_string(), row.name.to_string()))
            .collect(),
    );
    cx.set_global(names);
    let custom = crate::emoji::CustomEmoji::default();
    custom.set(&[matty_api::models::Emoji {
        id: "e-shipit".into(),
        name: "shipit".into(),
        update_at: 1,
        ..Default::default()
    }]);
    let emoji = crate::avatars::EmojiImages::default();
    if let Some(image) = crate::avatars::picture(
        include_bytes!("../assets/preview/emoji-shipit.png"),
        "image/png",
    ) {
        emoji.landed("e-shipit", 1, Some(image));
    }
    let icons = crate::avatars::TeamIcons::default();
    if let Some(image) = crate::avatars::picture(
        include_bytes!("../assets/preview/team-design-guild.png"),
        "image/png",
    ) {
        icons.landed("design-guild", 1, Some(image));
    }
    cx.set_global(custom);
    cx.set_global(emoji);
    cx.set_global(icons);
}

/// Everyone who posts in the fixtures, for the profile card.
pub fn profiles() -> Vec<UserProfile> {
    let profile = |username: &str,
                   display_name: &str,
                   position: Option<&str>,
                   presence,
                   status: Option<(&str, &str)>,
                   time_zone: Option<&str>| UserProfile {
        user_id: format!("u-{username}").into(),
        username: username.into(),
        display_name: display_name.into(),
        position: position.map(Into::into),
        presence,
        status: status.map(|(emoji, text)| crate::custom_status::StatusLine {
            emoji: emoji.into(),
            text: text.into(),
            until: None,
            duration: Default::default(),
        }),
        time_zone: time_zone.map(Into::into),
        email: Some(format!("{username}@example.com").into()),
        full_name: Some(display_name.into()),
        ..Default::default()
    };
    vec![
        profile(
            "priya",
            "Priya Nair",
            Some("Product designer"),
            Presence::Online,
            Some(("calendar", "In a design review")),
            Some("Asia/Kolkata"),
        ),
        profile(
            "sam",
            "Sam Okafor",
            Some("Release manager"),
            Presence::Away,
            None,
            Some("Africa/Lagos"),
        ),
        profile(
            "lena",
            "Lena Fischer",
            Some("Engineer, Windows"),
            Presence::Dnd,
            Some(("headphones", "Heads down")),
            Some("Europe/Berlin"),
        ),
        profile(
            "jonas",
            "Jonas Weber",
            Some("Support"),
            if preview_is("ooo") {
                Presence::OutOfOffice
            } else {
                Presence::Offline
            },
            None,
            None,
        ),
        profile(
            "arya",
            "Arya",
            Some("Maintainer"),
            Presence::Online,
            None,
            None,
        ),
    ]
}

/// The user's unsent messages, for the Drafts view.
pub fn drafts() -> DraftsModel {
    DraftsModel {
        drafts: vec![
            Draft { channel_id: "design".into(), channel_name: "design".into(), body: "Proposal for the empty states: one icon in a tinted circle, a `title` line and **one** sentence, never a paragraph. Screens in the PR.".into(), updated: "Today 10:12".into(), ..Default::default() },
            Draft { channel_id: "general".into(), channel_name: "general".into(), thread_root: Some("p5".into()), body: "Also added it to the README so nobody has to ask again.".into(), updated: "Yesterday 17:03".into(), ..Default::default() },
        ],
    }
}

/// Puts the fixture drafts in the composers' book, so their channels show
/// the sidebar's pencil and their composers open with the text.
/// `MATTY_PREVIEW_THEME` names a built-in Mattermost theme (`Denim`,
/// `Sapphire`, `Quartz`, `Indigo`, `Onyx`) or holds a theme's JSON, which
/// stands in for the account's (#214). Returns whether it was set.
pub fn seed_theme(cx: &mut gpui_kit::App) -> bool {
    use crate::mattermost_theme::{ServerThemes, Theme};
    let Ok(value) = std::env::var("MATTY_PREVIEW_THEME") else {
        return false;
    };
    let theme = Theme::built_in(&value).unwrap_or_else(|| Theme::parse(&value));
    ServerThemes::preview(theme, value, cx);
    true
}

pub fn seed_drafts(cx: &mut gpui_kit::App) {
    use crate::composer_draft::{DraftBook, DraftKey, Kept};
    let now = crate::clock::now().timestamp().as_millisecond();
    for draft in drafts().drafts {
        let key = match draft.thread_root {
            Some(root) => DraftKey::thread(draft.channel_id, root),
            None => DraftKey::channel(draft.channel_id),
        };
        let kept = Kept {
            text: draft.body,
            update_at: now - if key.is_thread() { 86_400_000 } else { 600_000 },
            ..Kept::default()
        };
        DraftBook::put(key, kept, cx);
    }
}

/// The threads the user follows, for the Threads view.
pub fn threads() -> ThreadsModel {
    let row = |channel_id: &str,
               post_id: &str,
               participants: &[&str],
               (unread_replies, unread_mentions)| {
        let thread = thread(channel_id, post_id)?;
        let last = thread.replies.last()?;
        Some(ThreadRow {
            channel_id: channel_id.into(),
            summary: ReplySummary {
                count: thread.reply_count,
                last_time: last.time,
                last_day: last.day.clone(),
                last_at: 0,
                participants: participants.iter().map(|name| (*name).into()).collect(),
                participant_ids: participants.iter().map(|name| person(name)).collect(),
                following: true,
                unread_replies,
                unread_mentions,
            },
            thread,
        })
    };
    let threads: Vec<ThreadRow> = [
        row("general", "p2", &["Lena Fischer"], (1, 0)),
        row("design", "p6", &["Priya Nair", "Sam Okafor"], (2, 1)),
        row("general", "p5", &["Arya", "Jonas Weber"], (3, 0)),
        row("help-desk", "p8", &["Arya", "Sam Okafor"], (0, 0)),
    ]
    .into_iter()
    .flatten()
    .collect();
    // `MATTY_PREVIEW_THREADS=<n>` repeats them to `n`, each its own thread,
    // for scrolling a long list.
    let threads = match long_threads() {
        Some(count) => threads
            .iter()
            .cycle()
            .take(count)
            .enumerate()
            .map(|(index, row)| {
                let mut row = row.clone();
                row.thread.root.id = format!("{}-{index}", row.thread.root.id).into();
                row
            })
            .collect(),
        None => threads,
    };
    ThreadsModel {
        threads,
        loading: false,
        more: preview_is("loading"),
        failed: false,
    }
}

/// The selected post and any replies in its preview conversation.
pub fn thread(channel_id: &str, post_id: &str) -> Option<ThreadModel> {
    thread_in(&channel(channel_id)?, post_id)
}

/// Use the displayed transcript for posts sent or received since launch.
pub(crate) fn thread_in(channel: &ChannelModel, post_id: &str) -> Option<ThreadModel> {
    let mut thread = thread_posts(channel, post_id)?;
    // Its authors, as `Live::thread_model` fills them.
    thread.people = profiles();
    thread.people.retain(|person| {
        std::iter::once(&thread.root)
            .chain(&thread.replies)
            .any(|post| post.author_id == person.user_id)
    });
    Some(thread)
}

/// [`thread_in`]'s root and replies, without the people who wrote them.
fn thread_posts(channel: &ChannelModel, post_id: &str) -> Option<ThreadModel> {
    let root = channel
        .posts
        .iter()
        .find(|post| post.id.as_ref() == post_id)?
        .clone();
    let reply = |id: &str, author: &str, time: &str, body: &str, continues: bool| Post {
        id: format!("{}-{id}", root.id).into(),
        author: author.into(),
        author_id: person(author),
        time: hm(time),
        day: root.day.clone(),
        date: root.date.clone(),
        body: body.into(),
        continues,
        mine: author == "Arya",
        ..Default::default()
    };
    // Build Bot's thread carries the deploy conversation (#211): a reply
    // with its own buttons and an answer only the viewer sees.
    if post_id == "p3b" {
        return Some(ThreadModel {
            channel_id: channel.id.clone(),
            channel_name: channel.name.clone(),
            replies: vec![
                reply(
                    "r1",
                    "Arya",
                    "09:22",
                    "Approving for Frankfurt; US East can wait for tomorrow.",
                    false,
                ),
                Post {
                    embeds: vec![crate::embeds::Embed::Attachment(
                        crate::embeds::AttachmentCard {
                            color: "warning".into(),
                            title: "Deploy 1482 to eu-central-1".into(),
                            text: "Waiting for a second approval before traffic shifts.".into(),
                            footer: "matty / deploy.yml".into(),
                            actions: thread_actions(),
                            ..Default::default()
                        },
                    )],
                    // Posted through the deploy webhook: its glyph, not
                    // its creator's picture.
                    webhook: Some(crate::webhooks::Webhook::default()),
                    ..reply(
                        "r2",
                        "Build Bot",
                        "09:23",
                        "One more approval and traffic shifts.",
                        false,
                    )
                },
                Post {
                    status: PostStatus::Ephemeral,
                    ..reply(
                        "r3",
                        "Build Bot",
                        "09:24",
                        "You approved this deploy. Priya has been asked for the second approval.",
                        false,
                    )
                },
            ],
            root: Post {
                continues: false,
                ..root
            },
            following: true,
            reply_count: 3,
            rights: crate::right_pane::ThreadRights {
                delete_others: true,
                ..Default::default()
            },
            ..Default::default()
        });
    }
    let direct = channel.kind.is_direct();
    let replies = match post_id {
        "p2" => vec![reply(
            "r1",
            "Lena Fischer",
            "10:02",
            "Thanks, I found the checklist.",
            false,
        )],
        "p5" => vec![
            reply(
                "r1",
                "Arya",
                "08:09",
                "Look under docs in the repository.",
                false,
            ),
            reply("r2", "Jonas Weber", "08:12", "Is it DESIGN.md?", false),
            Post {
                status: if queued() > 0 {
                    PostStatus::Pending
                } else {
                    PostStatus::Sent
                },
                ..reply("r3", "Arya", "08:13", "Yes, that's the one.", false)
            },
        ],
        "p6" => vec![
            reply(
                "r1",
                "Sam Okafor",
                "08:09",
                "Reproduced on Windows 11 at 480px. The switcher keeps its minimum width.",
                false,
            ),
            reply(
                "r2",
                "Priya Nair",
                "09:48",
                "@arya could you check the fix in #79?",
                false,
            ),
        ],
        "p8" => vec![
            reply(
                "r1",
                "Arya",
                "08:34",
                "Does highlighting work for Rust?",
                false,
            ),
            reply(
                "r2",
                "Sam Okafor",
                "08:35",
                "Yes, use a fenced block with the language name. To show the fences \
                 themselves, wrap them in four backticks:\n\n````\n```md\n\
                 ![Diagram](https://example.com/diagram.png =300x200)\n```\n````",
                false,
            ),
            reply("r3", "Arya", "08:36", "That worked, thanks!", false),
        ],
        _ => vec![],
    };
    let older = post_id == "p5" && preview_is("loading");
    Some(ThreadModel {
        channel_id: channel.id.clone(),
        channel_name: channel.name.clone(),
        direct,
        reply_count: if older { 12 } else { replies.len() },
        replies,
        root: Post {
            continues: false,
            ..root
        },
        following: true,
        older,
        rights: crate::right_pane::ThreadRights {
            delete_others: true,
            ..Default::default()
        },
        ..Default::default()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every fixture builds; a bad literal would otherwise only show up
    /// when someone runs the preview.
    #[test]
    fn fixtures_build() {
        let sidebar = sidebar();
        let ids: Vec<_> = sidebar.rows().map(|row| row.id.clone()).collect();
        assert!(!ids.is_empty());
        assert_eq!(uploads().len(), 4);
        let directory = directory();
        assert_eq!(directory.iter().filter(|c| !c.joined).count(), 5);
        for entry in directory.iter().filter(|c| c.joined) {
            assert!(channel(&entry.id).is_some(), "{} has a fixture", entry.id);
        }
        joined_channel(&directory[0]);
        assert_eq!(incoming("general").len(), 2);
        assert!(incoming("design").is_empty());
        for id in &ids {
            if let Some(channel) = channel(id) {
                assert_eq!(channel.pinned, pinned(&channel).len());
                if matches!(channel.kind, ChannelKind::Direct { .. }) {
                    assert_eq!(channel.members, 2);
                    assert!(channel.posts.iter().all(|post| post.mine
                        || post.author_id == channel.person.as_ref().unwrap().user_id));
                }
                for post in &channel.posts {
                    thread(id, &post.id);
                }
            }
        }
        assert!(!saved().is_empty());
        let today = crate::clock::now()
            .start_of_day()
            .unwrap()
            .timestamp()
            .as_millisecond();
        let mentions = mentions();
        assert_eq!(mentions.len(), 2);
        for item in mentions {
            assert!(
                channel(&item.channel_id)
                    .unwrap()
                    .posts
                    .iter()
                    .any(|post| post.id == item.post.id && post.mentions_me)
            );
            assert!(item.post.created_ms >= today);
        }
        assert!(!profiles().is_empty());
        assert!(!drafts().drafts.is_empty());
        assert!(!threads().threads.is_empty());
    }

    #[test]
    fn the_sidebar_counts_the_preview_threads() {
        let (sidebar, threads) = (sidebar(), threads());
        assert_eq!(sidebar.unread_threads, threads.unread());
        assert_eq!(sidebar.thread_mentions, threads.mentions());
    }

    #[test]
    fn search_filters_by_words_author_and_channel() {
        assert!(!search("title bar").is_empty());
        assert!(
            search("title bar from:priya")
                .iter()
                .all(|r| r.post.author == "Priya Nair")
        );
        assert!(
            search("in:general")
                .iter()
                .all(|r| r.channel_id == "general")
        );
        assert!(search("no such words anywhere").is_empty());
    }
}
