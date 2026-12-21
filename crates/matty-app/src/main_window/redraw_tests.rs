//! What everyday server events redraw. Every case sends sync's change sets
//! through the queue the window reads, as the engine would, and counts the
//! views rendered and the rows built until the window settles.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, ScrollDelta,
    ScrollEvent, TestAppContext, VisualTestContext, point, px, size,
};
use matty_api::models::{Channel, ChannelMember, Post, Reaction, User};
use matty_model::sidebar::SidebarChannel;
use matty_model::threads::ThreadSummary;
use matty_sync::{Arrived, ChangeSet, Connection};

use super::MainWindow;
use super::switch_tests::launch;
use crate::live::tests::{self, change, channel, section, team, written};
use crate::perf::Drawn;

const START: i64 = 1_700_000_000_000;

/// The window over an account with 30 channels and 40 messages in `town`,
/// and the queue it reads sync's changes from.
struct Scene<'a> {
    view: Entity<MainWindow>,
    sender: async_channel::Sender<ChangeSet>,
    cx: &'a mut VisualTestContext,
    /// The sidebar's channels and `town`'s posts as sync last sent them.
    channels: Vec<SidebarChannel>,
    posts: Vec<Post>,
}

fn user(id: &str) -> User {
    tests::user(id, id)
}

fn post(id: usize, author: &str) -> Post {
    Post {
        create_at: START + id as i64 * 1000,
        ..written(
            format!("town-{id}"),
            "town",
            author,
            format!("message {id}"),
        )
    }
}

fn status(user: &str, status: &str) -> ChangeSet {
    change::presence([tests::status(user, status)])
}

fn typing(user: &str, channel: &str) -> ChangeSet {
    ChangeSet::Typing {
        user_id: user.into(),
        channel_id: channel.into(),
        parent_id: String::new(),
    }
}

fn arrived(post: &Post) -> ChangeSet {
    ChangeSet::Arrived(Arc::new(Arrived {
        post: post.clone(),
        channel_type: "O".into(),
        channel_display_name: post.channel_id.clone(),
        sender_name: format!("@{}", post.user_id),
        team_display_name: "Team t1".into(),
        team_id: "t1".into(),
        mentioned: false,
        followed: false,
        channel_props: Default::default(),
        collapsed_threads: false,
    }))
}

fn picture(user: &str) -> ChangeSet {
    let mut png = Vec::new();
    image::DynamicImage::new_rgb8(2, 2)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    ChangeSet::Picture {
        picture: matty_sync::Picture::Avatar,
        id: user.into(),
        version: 0,
        image: Some((png.into(), "image/png".into())),
    }
}

fn thread_list(replies: i64) -> ChangeSet {
    ChangeSet::ThreadList {
        team_id: "t1".into(),
        threads: Arc::from(vec![ThreadSummary {
            id: "town-3".into(),
            channel_id: "town".into(),
            reply_count: replies,
            last_reply_at: START + replies,
            last_viewed_at: START + replies,
            unread_replies: 0,
            unread_mentions: 0,
            participants: vec!["bob".into()],
        }]),
        roots: Arc::from(vec![post(3, "bob")]),
        newest: Arc::from(vec![]),
        more: false,
        failed: false,
        answered: true,
    }
}

impl<'a> Scene<'a> {
    fn new(cx: &'a mut TestAppContext) -> Self {
        // As in the app.
        cx.update(|cx| cx.set_nested_view_caching(true));
        let (view, sender, cx) = launch(cx);
        // A scrollbar that moved draws its view again to fade out, timed by
        // the real clock: a frame at any point of the tests' own clock.
        cx.update(|_, cx| {
            let scrollbar = &mut gpui_kit::base::Theme::global_mut(cx).scrollbar;
            *scrollbar = scrollbar
                .clone()
                .with_motion(scrollbar.motion().with_idle(Duration::ZERO));
        });
        cx.simulate_resize(size(px(1500.), px(900.)));
        let mut channels = vec![
            channel("town", "O", 0, 0),
            channel("general", "O", 3, 0),
            channel("dm", "D", 0, 0),
        ];
        channels.extend((3..30).map(|at| channel(&format!("c{at}"), "O", 0, 0)));
        let posts = (0..40)
            .map(|at| post(at, if at % 2 == 0 { "ada" } else { "bob" }))
            .collect();
        let mut scene = Self {
            view,
            sender,
            cx,
            channels,
            posts,
        };
        let opening = [
            ChangeSet::Connection(Connection::Loaded),
            change::users([user("me"), user("ada"), user("bob"), user("dm-user")]),
            scene.sidebar(),
            scene.unreads(),
        ];
        scene.send(opening);
        scene.view.update_in(scene.cx, |this, window, cx| {
            this.show_channel("town".into(), window, cx);
        });
        let posts = [
            scene.snapshot(),
            ChangeSet::History {
                channel_id: "town".into(),
                at_start: true,
                at_end: true,
                failed: false,
            },
        ];
        scene.send(posts);
        scene.settle();
        scene
    }

    fn sidebar(&self) -> ChangeSet {
        ChangeSet::Sidebar {
            team_id: "t1".into(),
            sections: Arc::from(vec![section("c1", self.channels.clone())]),
        }
    }

    fn unreads(&self) -> ChangeSet {
        let mut team = team("t1");
        team.has_unreads = self.channels.iter().any(|c| c.unreads.messages > 0);
        ChangeSet::Unreads {
            teams: Arc::from(vec![team]),
        }
    }

    fn snapshot(&self) -> ChangeSet {
        ChangeSet::Posts {
            channel_id: "town".into(),
            posts: Arc::from(self.posts.clone()),
        }
    }

    /// Lets timers and follow-up frames run out, so only what comes next
    /// is counted.
    fn settle(&mut self) {
        self.cx.run_until_parked();
        self.cx.executor().advance_clock(Duration::from_secs(8));
        self.cx.run_until_parked();
        self.cx.update(|window, cx| window.draw(cx).clear(cx));
        self.cx.run_until_parked();
        crate::perf::take_drawn();
    }

    fn send(&mut self, changes: impl IntoIterator<Item = ChangeSet>) -> [usize; 12] {
        crate::perf::take_drawn();
        for change in changes {
            self.sender.try_send(change).unwrap();
        }
        self.cx.run_until_parked();
        crate::perf::take_drawn()
    }

    /// Pictures for `people`, each on its own as they come from the server,
    /// and the wait for more of them.
    fn send_pictures(&mut self, people: &[&str]) -> [usize; 12] {
        crate::perf::take_drawn();
        for person in people {
            self.sender.try_send(picture(person)).unwrap();
            self.cx.run_until_parked();
        }
        self.cx.executor().advance_clock(super::PICTURE_REFRESH);
        self.cx.run_until_parked();
        crate::perf::take_drawn()
    }

    /// A message in `town` from Ada, with all the engine sends with it.
    fn post_here(&mut self) -> [ChangeSet; 4] {
        let new = post(self.posts.len(), "ada");
        self.posts.push(new.clone());
        self.channels[0].active_at = new.create_at;
        [
            arrived(&new),
            self.sidebar(),
            self.unreads(),
            self.snapshot(),
        ]
    }

    /// One in `general`, which is unread already.
    fn post_elsewhere(&mut self) -> [ChangeSet; 3] {
        let row = &mut self.channels[1];
        row.unreads.messages += 1;
        row.active_at = START + 1_000_000 + row.unreads.messages;
        let new = Post {
            id: format!("general-{}", row.unreads.messages),
            channel_id: "general".into(),
            ..post(0, "ada")
        };
        [arrived(&new), self.sidebar(), self.unreads()]
    }

    /// Every case, by name, with what it drew.
    fn run(&mut self) -> Vec<(&'static str, [usize; 12])> {
        // Opening the scene cleared unread marks sync still has.
        let sidebar = self.sidebar();
        self.send([sidebar]);
        self.settle();
        let mut out = Vec::new();
        let mut case = |scene: &mut Self, name, changes: Vec<ChangeSet>| {
            let drew = scene.send(changes);
            out.push((name, drew));
            scene.settle();
        };
        let changes = vec![self.unreads()];
        case(self, "unreads, same", changes);
        let changes = vec![self.sidebar(), self.unreads()];
        case(self, "sidebar and unreads, same", changes);
        case(self, "typing here", vec![typing("ada", "town")]);
        // The same person goes on typing: the name is up already.
        self.send([typing("ada", "town")]);
        case(self, "typing here, still", vec![typing("ada", "town")]);
        case(self, "typing elsewhere", vec![typing("dm-user", "general")]);
        case(self, "status of a stranger", vec![status("eve", "online")]);
        case(
            self,
            "status of a DM's person",
            vec![status("dm-user", "online")],
        );
        case(self, "status of an author", vec![status("ada", "online")]);
        let changes = self.post_elsewhere().to_vec();
        case(self, "post elsewhere", changes);
        let changes = self.post_here().to_vec();
        case(self, "post here", changes);
        self.posts[38].metadata.reactions = vec![Reaction {
            user_id: "bob".into(),
            post_id: "town-38".into(),
            emoji_name: "tada".into(),
            create_at: START,
        }];
        let changes = vec![self.snapshot()];
        case(self, "reaction here", changes);
        let changes = vec![self.snapshot()];
        case(self, "posts, same", changes);
        let changes = vec![thread_list(1), self.unreads()];
        case(self, "thread list", changes.clone());
        case(self, "thread list, same", changes);
        case(self, "users, same", vec![change::users([user("ada")])]);
        case(
            self,
            "users, a stranger",
            vec![change::users([user("eve")])],
        );
        let renamed = User {
            nickname: "Ada L".into(),
            ..user("ada")
        };
        case(self, "an author renamed", vec![change::users([renamed])]);
        // The first is drawn, and again once it is decoded.
        out.push(("a picture", self.send_pictures(&["bob"])));
        self.settle();
        let others = ["ada", "bob", "dm-user", "me", "eve"];
        out.push(("five pictures", self.send_pictures(&others)));
        self.settle();
        // `general`, read on another device.
        self.channels[1].unreads = Default::default();
        let changes = vec![self.sidebar(), self.unreads()];
        out.push(("read elsewhere", self.send(changes)));
        out
    }

    fn open_thread(&mut self) {
        self.view.update_in(self.cx, |this, _, cx| {
            this.open_thread("town-2".into(), cx);
        });
        let replies = (100..105).map(|at| Post {
            root_id: "town-2".into(),
            ..post(at, "bob")
        });
        let thread = ChangeSet::Thread {
            root_id: "town-2".into(),
            posts: std::iter::once(post(2, "ada")).chain(replies).collect(),
            older: false,
            failed: false,
        };
        self.send([thread]);
        self.settle();
    }
}

/// The views among `drew`'s counts, each with how often it rendered when
/// that is more than once.
fn views(drew: &[usize; 12]) -> String {
    let [
        window,
        sidebar,
        _,
        channel,
        transcript,
        _,
        pane,
        thread,
        _,
        threads,
        ..,
    ] = *drew;
    [
        ("window", window),
        ("sidebar", sidebar),
        ("channel", channel),
        ("transcript", transcript),
        ("pane", pane),
        ("thread", thread),
        ("threads", threads),
    ]
    .into_iter()
    .filter(|(_, count)| *count > 0)
    .map(|(view, count)| match count {
        1 => view.to_owned(),
        _ => format!("{view} x{count}"),
    })
    .collect::<Vec<_>>()
    .join(", ")
}

/// Prints the counts, and checks which views `rows` drew. The window's own
/// view renders on every frame.
fn check(rows: &[(&'static str, [usize; 12])], expected: &[(&'static str, &str)]) {
    println!("\nwindow, sidebar (rows), channel, transcript (rows), pane, thread (rows), threads");
    for (name, [w, s, sr, c, t, m, p, th, r, l, ..]) in rows {
        println!("{name:<26} {w} | {s} ({sr}) | {c} | {t} ({m}) | {p} | {th} ({r}) | {l}");
    }
    let drew: Vec<_> = rows
        .iter()
        .map(|(name, drew)| (*name, views(drew)))
        .collect();
    let drew: Vec<_> = drew.iter().map(|(n, v)| (*n, v.as_str())).collect();
    assert_eq!(drew, expected);
}

/// What each event may redraw with only a channel open.
const ALONE: [(&str, &str); 20] = [
    ("unreads, same", ""),
    ("sidebar and unreads, same", ""),
    ("typing here", "window, channel"),
    ("typing here, still", ""),
    ("typing elsewhere", "window, sidebar"),
    ("status of a stranger", ""),
    ("status of a DM's person", "window, sidebar"),
    ("status of an author", "window, channel, transcript"),
    ("post elsewhere", ""),
    ("post here", "window, channel, transcript"),
    ("reaction here", "window, channel, transcript"),
    ("posts, same", ""),
    ("thread list", "window"),
    ("thread list, same", ""),
    ("users, same", ""),
    ("users, a stranger", ""),
    ("an author renamed", "window, channel, transcript"),
    ("a picture", "window x2, sidebar, channel x2, transcript x2"),
    ("five pictures", "window, sidebar, channel, transcript"),
    // The end of the transcript offers the next unread channel.
    ("read elsewhere", "window, sidebar, channel, transcript"),
];

#[gpui_kit::test]
fn a_server_event_redraws_what_it_changed(cx: &mut TestAppContext) {
    check(&Scene::new(cx).run(), &ALONE);
}

/// Going back to a channel shows what the window kept of it, the answers
/// that repeat it draw nothing more, and new counts leave the messages alone.
#[gpui_kit::test]
fn a_channel_opened_again_is_drawn_once(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    let open = |scene: &mut Scene, id: &'static str| {
        scene.view.update_in(scene.cx, |this, window, cx| {
            this.show_channel(id.into(), window, cx);
        });
        scene.cx.run_until_parked();
    };
    let answers = [
        ChangeSet::Channel {
            channel: Arc::new(Channel {
                id: "town".into(),
                kind: "O".into(),
                display_name: "town".into(),
                header: "Ship it".into(),
                ..Default::default()
            }),
            member: Some(Arc::new(ChannelMember {
                channel_id: "town".into(),
                user_id: "me".into(),
                roles: "channel_user".into(),
                ..Default::default()
            })),
        },
        scene.snapshot(),
        ChangeSet::AppBindings {
            channel_id: "town".into(),
            bindings: Arc::from([]),
        },
        change::stats("town", 12, 0),
    ];
    scene.send(answers.clone());
    scene.settle();
    open(&mut scene, "general");
    scene.send([change::posts("general", [])]);
    scene.settle();

    open(&mut scene, "town");
    let drew = crate::perf::take_drawn();
    assert_eq!(views(&drew), "window, sidebar, channel, transcript");
    for answer in answers {
        let what = format!("{answer:?}");
        assert_eq!(views(&scene.send([answer])), "", "{what:.60}");
    }
    // The view doesn't keep that the channel's first message is loaded:
    // its beginning shows above the messages once sync says so.
    let start = ChangeSet::History {
        channel_id: "town".into(),
        at_start: true,
        at_end: true,
        failed: false,
    };
    let drew = scene.send([start.clone()]);
    assert_eq!(views(&drew), "window, channel, transcript");
    scene.settle();
    assert_eq!(views(&scene.send([start])), "", "the same history");
    // Someone joined meanwhile, which only the header counts.
    let joined = scene.send([change::stats("town", 13, 0)]);
    assert_eq!(views(&joined), "window, channel");
}

/// A thread beside the channel is drawn again only for what it shows.
#[gpui_kit::test]
fn a_server_event_leaves_an_open_thread_alone(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.open_thread();
    let expected = ALONE.map(|(name, views)| match name {
        "status of an author" | "an author renamed" | "five pictures" => {
            (name, format!("{views}, pane, thread"))
        }
        "a picture" => (name, format!("{views}, pane x2, thread x2")),
        _ => (name, views.to_owned()),
    });
    let expected: Vec<_> = expected.iter().map(|(n, v)| (*n, v.as_str())).collect();
    check(&scene.run(), &expected);
}

/// People start and stop talking all the time in a call, and its clock
/// ticks every second. Only the window's own view draws for it, with the
/// call's bar over the sidebar, or in the channel's header without one.
#[gpui_kit::test]
fn a_call_redraws_only_its_bar(cx: &mut TestAppContext) {
    use crate::calls::{self, tests::change_call};
    use matty_calls::Participant;

    cx.update(calls::install);
    let mut scene = Scene::new(cx);
    calls::tests::put_in_call(&["Ada", "Bob"], 0, true, scene.cx);
    scene.settle();
    for bar in ["calls.bar", "calls.pill"] {
        assert!(scene.cx.debug_bounds(bar).is_some(), "{bar}");
        let mut case = |name: &str, expected: &str, act: &dyn Fn(&mut VisualTestContext)| {
            crate::perf::take_drawn();
            act(scene.cx);
            scene.cx.run_until_parked();
            let drew = views(&crate::perf::take_drawn());
            assert_eq!(drew, expected, "{bar}: {name}");
        };
        let mut change = |name: &str, expected: &str, change: &dyn Fn(&mut matty_calls::Call)| {
            case(name, expected, &|cx| {
                cx.update(|_, cx| change_call(cx, |call| change(call)))
            });
        };
        change("someone talks", "window", &|call| {
            call.participants[0].talking = true
        });
        change("and stops", "window", &|call| {
            call.participants[0].talking = false
        });
        change("someone mutes", "window", &|call| {
            call.participants[1].muted = true
        });
        change("nothing", "window", &|_| {});
        // The header's button says how many are in it.
        change("someone joins", "window, channel", &|call| {
            call.participants.push(Participant {
                session_id: format!("s{}", call.participants.len()),
                user_id: "u0".into(),
                ..Participant::default()
            })
        });
        case("the clock", "window", &|cx| {
            cx.executor().advance_clock(Duration::from_secs(1))
        });
        case("muting", "window", &|cx| {
            cx.dispatch_action(crate::actions::ToggleCallMute)
        });
        scene.cx.dispatch_action(crate::actions::ToggleSidebar);
        scene.settle();
    }
}

/// Nor for a new message while a word is selected, as after copying it.
#[gpui_kit::test]
fn a_new_message_leaves_an_open_thread_alone_with_a_word_selected(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.open_thread();
    // A double click on the first line of text down from the middle.
    let word = (50..70).find_map(|line| {
        let position = point(px(350.), px(line as f32 * 8.));
        let (button, click_count) = (MouseButton::Left, 2);
        scene.cx.simulate_event(MouseDownEvent {
            button,
            position,
            click_count,
            ..Default::default()
        });
        scene.cx.simulate_event(MouseUpEvent {
            button,
            position,
            click_count,
            ..Default::default()
        });
        scene.cx.run_until_parked();
        let word = scene
            .cx
            .update(gpui_kit::base::TextSelection::selected_text);
        (!word.is_empty()).then_some(word)
    });
    assert_eq!(word.as_deref().map(str::trim), Some("message"));
    scene.settle();
    let changes = scene.post_here();
    let drew = views(&scene.send(changes));
    assert!(
        drew.contains("transcript") && !drew.contains("thread"),
        "{drew}"
    );
}

#[gpui_kit::test]
fn a_server_event_leaves_the_second_split_pane_alone(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.view.update_in(scene.cx, |this, window, cx| {
        this.open_in_split("general".into(), window, cx);
    });
    scene.settle();
    let expected = ALONE.map(|(name, views)| match name {
        // Pictures show in both panes.
        "a picture" => (name, "window x2, sidebar, channel x3, transcript x3"),
        "five pictures" => (name, "window, sidebar, channel x2, transcript x2"),
        _ => (name, views),
    });
    check(&scene.run(), &expected);
}

/// A dialog draws the view it is in, and the box that loses the focus to it
/// or gets it back. The sidebar and the messages behind it keep their last
/// frame, both as it opens and as it closes.
#[gpui_kit::test]
fn a_dialog_leaves_the_panes_behind_it_alone(cx: &mut TestAppContext) {
    use gpui_kit::Role;
    use gpui_kit::test::TestQueryExt as _;

    let mut scene = Scene::new(cx);
    scene.open_thread();
    scene.cx.update(|window, _| window.activate_window());
    let modifier = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    for in_composer in [false, true] {
        if in_composer {
            scene.view.update_in(scene.cx, |this, window, cx| {
                this.channel
                    .update(cx, |view, cx| view.focus_composer(window, cx));
            });
        }
        // The quick switcher, New message and Settings.
        for key in ["k", "shift-k", ","] {
            let shortcut = format!("{modifier}-{key}");
            for (keys, open) in [(shortcut.as_str(), true), ("escape", false)] {
                scene.settle();
                scene.cx.simulate_keystrokes(keys);
                scene.cx.run_until_parked();
                // Leaving the update draws what the last frame asked for.
                let elements = scene.cx.update(|window, _| window.elements());
                let drew = crate::perf::take_drawn();
                let case = format!("{shortcut}, {keys}, composer {in_composer}: {drew:?}");
                let shown = elements.iter().any(|one| one.role() == Some(Role::Dialog));
                assert_eq!(shown, open, "{case}");
                let [window, sidebar, _, channel, transcript, _, pane, thread, ..] = drew;
                assert!(window > 0, "{case}");
                assert_eq!(sidebar + transcript + pane + thread, 0, "{case}");
                assert!(in_composer || channel == 0, "{case}");
            }
        }
    }
}

/// What the window shows, element by element.
fn shown(cx: &mut VisualTestContext) -> Vec<String> {
    use gpui_kit::test::TestQueryExt as _;
    cx.update(|window, _| {
        let elements = window.elements();
        elements.iter().map(|one| format!("{one:?}")).collect()
    })
}

/// A dialog that opens, is used and closes always looks as it would with
/// every view in the window drawn again.
#[gpui_kit::test]
fn a_dialog_never_shows_an_old_picture(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.open_thread();
    scene.cx.update(|window, _| window.activate_window());
    for label in [
        "Quick switcher",
        "Direct messages",
        "Browse channels",
        "Create channel",
        "Mark all read",
        "Settings",
        "Keyboard shortcuts",
    ] {
        for keys in ["", "tab", "a", "down", "escape", "escape"] {
            if keys.is_empty() {
                let mut bindings = crate::actions::bindings().into_iter();
                let binding = bindings.find(|binding| binding.label == label).unwrap();
                let action = (binding.action)();
                scene
                    .cx
                    .update(|window, cx| window.dispatch_action(action, cx));
            } else {
                scene.cx.simulate_keystrokes(keys);
            }
            scene.cx.run_until_parked();
            let shown = self::shown(scene.cx);
            if keys.is_empty() {
                let dialog = |one: &String| one.contains("Dialog");
                assert!(shown.iter().any(dialog), "{label} did not open");
            }
            scene.cx.update(|window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
            });
            let whole = self::shown(scene.cx);
            let differs = shown.iter().zip(&whole).find(|(old, new)| old != new);
            assert_eq!(differs, None, "{label}, after {keys:?}");
            assert_eq!(shown.len(), whole.len(), "{label}, after {keys:?}");
        }
    }
}

/// Selects from `from` to `to` with the pointer, and returns the text.
fn drag(from: Point<Pixels>, to: Point<Pixels>, cx: &mut VisualTestContext) -> String {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    cx.update(gpui_kit::base::TextSelection::selected_text)
}

/// Messages scrolled into view beside a thread that is not drawn again
/// register after it, and out of order among themselves. A drag across them
/// still selects, and copies, in reading order.
#[gpui_kit::test]
fn a_drag_over_rows_scrolled_in_selects_in_reading_order(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.open_thread();
    let cx = &mut *scene.cx;
    let scroll_up = |cx: &mut VisualTestContext| {
        for _ in 0..2 {
            cx.simulate_event(ScrollEvent {
                position: point(px(600.), px(400.)),
                delta: ScrollDelta::Pixels(point(px(0.), px(150.))),
                ..Default::default()
            });
            cx.run_until_parked();
        }
    };
    let (top, bottom) = (point(px(345.), px(150.)), point(px(500.), px(600.)));
    let mut above = 40;
    for round in 0..2 {
        scroll_up(cx);
        // Down, then up over the same messages.
        for (from, to) in [(top, bottom), (bottom, top)] {
            let messages: Vec<usize> = drag(from, to, cx)
                .split_whitespace()
                .filter_map(|word| word.parse().ok())
                .collect();
            assert!(messages.len() > 3, "round {round}: {messages:?}");
            assert!(messages.is_sorted(), "round {round}: {messages:?}");
            assert!(messages[0] <= above, "scrolled up: {messages:?}");
            above = messages[0];
        }
        // A selection inside one message leaves the order of the rows
        // scrolled in next unknown, until the next drag needs it.
        drag(top, point(top.x + px(20.), top.y), cx);
    }
}

/// Text dragged over the window draws the box it is over for its caret, and
/// nothing else: the views under it keep their last frame, and only the
/// window's own view draws the preview of Matty's own text as it moves.
#[gpui_kit::test]
fn dragged_text_redraws_only_the_box_it_is_over(cx: &mut TestAppContext) {
    use gpui_kit::test::TestQueryExt as _;
    use gpui_kit::{DraggedText, FileDropEvent};

    let mut scene = Scene::new(cx);
    scene.open_thread();
    scene.cx.update(|window, _| window.activate_window());
    let mut boxes = scene
        .cx
        .update(|window, _| window.find_all_by_label("Message"));
    boxes.sort_by_key(|one| f32::from(one.bounds().left()) as i32);
    let text = boxes[0].bounds();
    let start = point(text.left() + px(1.), text.center().y);
    scene
        .cx
        .simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    scene
        .cx
        .simulate_mouse_up(start, MouseButton::Left, Modifiers::none());
    scene.cx.simulate_input("one two three");
    scene.settle();

    let rows = point(px(700.), px(300.));
    let end = point(text.right() - px(20.), start.y);
    let moves = [
        ("over the messages", rows, ""),
        ("on over the messages", rows + point(px(9.), px(60.)), ""),
        ("into the box", start, "window, channel"),
        ("on at the same letter", start + point(px(1.), px(0.)), ""),
        ("to its last letter", end, "window, channel"),
        ("out of the box", rows, "window, channel"),
    ];
    let entered = FileDropEvent::TextEntered {
        position: rows,
        text: DraggedText::new("words"),
    };
    scene.cx.simulate_event(entered);
    scene.cx.run_until_parked();
    for (name, position, expected) in moves {
        crate::perf::take_drawn();
        scene.cx.simulate_event(FileDropEvent::Pending { position });
        scene.cx.run_until_parked();
        assert_eq!(views(&crate::perf::take_drawn()), expected, "{name}");
    }
    scene.cx.simulate_event(FileDropEvent::Exited);
    scene.settle();

    // The same with a message's text.
    let from = point(px(345.), px(300.));
    assert!(!drag(from, point(px(500.), px(360.)), scene.cx).is_empty());
    let selected = (0..40)
        .map(|step| from + point(px(4.), px(step as f32 * 4.)))
        .find(|at| {
            scene
                .cx
                .simulate_mouse_down(*at, MouseButton::Left, Modifiers::none());
            let near = *at + point(px(9.), px(0.));
            scene
                .cx
                .simulate_mouse_move(near, Some(MouseButton::Left), Modifiers::none());
            let drags = scene.cx.update(|_, cx| cx.is_dragging::<DraggedText>());
            if !drags {
                scene
                    .cx
                    .simulate_mouse_up(near, MouseButton::Left, Modifiers::none());
                drag(from, point(px(500.), px(360.)), scene.cx);
            }
            drags
        });
    assert!(selected.is_some(), "the selected text drags");
    scene.cx.run_until_parked();
    for (name, position, expected) in moves {
        crate::perf::take_drawn();
        scene
            .cx
            .simulate_mouse_move(position, Some(MouseButton::Left), Modifiers::none());
        scene.cx.run_until_parked();
        assert_eq!(views(&crate::perf::take_drawn()), expected, "{name}");
    }
}

/// Scrolling the messages leaves the header and the composer as they were.
#[gpui_kit::test]
fn scrolling_leaves_the_header_and_composer_alone(cx: &mut TestAppContext) {
    let scene = Scene::new(cx);
    scene.cx.update(|window, _| window.activate_window());
    // The transcript, what is over it and what is under it.
    let drew = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        let [_, _, _, _, transcript, .., above, below] = crate::perf::take_drawn();
        [transcript, above, below].map(|count| count > 0)
    };
    let wheel = |cx: &mut VisualTestContext| {
        cx.simulate_event(ScrollEvent {
            position: point(px(700.), px(300.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(60.))),
            ..Default::default()
        });
    };
    // The first frame after the channel was notified draws all of it.
    wheel(scene.cx);
    drew(scene.cx);
    wheel(scene.cx);
    assert_eq!(drew(scene.cx), [true, false, false], "scrolled");
}

/// The scrollbar shows for a scroll and fades, without the messages being
/// drawn again for every frame of it.
#[gpui_kit::test]
fn a_fading_scrollbar_leaves_the_messages_alone(cx: &mut TestAppContext) {
    let scene = Scene::new(cx);
    // Longer than the test takes: the real clock times the fade.
    const FADE: Duration = Duration::from_secs(60);
    scene.cx.update(|_, cx| {
        let scrollbar = &mut gpui_kit::base::Theme::global_mut(cx).scrollbar;
        let motion = scrollbar.motion().with_idle(FADE).with_enter(FADE);
        *scrollbar = scrollbar.clone().with_motion(motion);
    });
    // How often the messages are drawn over the next 60 frames.
    let frames = |cx: &mut VisualTestContext| {
        crate::perf::take_drawn();
        for _ in 0..60 {
            cx.executor().advance_clock(Duration::from_millis(16));
            cx.update(|window, cx| window.simulate_next_frame(cx));
            cx.run_until_parked();
        }
        crate::perf::take_drawn()[Drawn::Transcript as usize]
    };

    scene.cx.simulate_event(ScrollEvent {
        position: point(px(600.), px(400.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(150.))),
        ..Default::default()
    });
    // The shade at the bottom edge fades in during these.
    frames(scene.cx);
    let drew = frames(scene.cx);
    assert!(
        drew < 5,
        "the fade drew the messages {drew} times in 60 frames"
    );

    // A scrollbar that shows is drawn again when its time is up.
    scene.cx.executor().advance_clock(FADE);
    scene.cx.run_until_parked();
    assert!(crate::perf::take_drawn()[Drawn::Transcript as usize] > 0);
}

/// An account in thousands of channels builds the rows in view and a few
/// around them, filtered or not, and a screen reader still gets them all.
#[gpui_kit::test]
fn a_long_sidebar_builds_the_rows_in_view(cx: &mut TestAppContext) {
    const CHANNELS: usize = 2000;
    let mut scene = Scene::new(cx);
    let more = (scene.channels.len()..CHANNELS).map(|at| channel(&format!("c{at}"), "O", 1, 0));
    scene.channels.extend(more);
    let sidebar = scene.sidebar();
    scene.send([sidebar]);
    let rows = |scene: &mut Scene, name: &str| {
        scene.settle();
        for y in [400., 429.] {
            let over = point(px(150.), px(y));
            scene.cx.simulate_mouse_move(over, None, Modifiers::none());
            scene.cx.run_until_parked();
        }
        let hover = crate::perf::take_drawn();
        scene.cx.simulate_event(ScrollEvent {
            position: point(px(150.), px(400.)),
            delta: ScrollDelta::Pixels(point(px(0.), px(-5000.))),
            ..Default::default()
        });
        scene.cx.run_until_parked();
        let wheel = crate::perf::take_drawn();
        for [_, sidebar, rows, ..] in [hover, wheel] {
            assert!(sidebar > 0 && rows > 0, "{name}: the sidebar drew");
            assert!(rows <= sidebar * 45, "{name}: {rows} rows in {sidebar}");
        }
    };
    rows(&mut scene, "every channel");
    scene.view.update(scene.cx, |this, cx| {
        this.sidebar
            .update(cx, |sidebar, cx| sidebar.set_unreads_only(true, cx));
    });
    rows(&mut scene, "unread ones");

    scene.settle();
    scene.cx.simulate_accessibility_activation();
    scene.cx.run_until_parked();
    let [_, sidebar, rows, ..] = crate::perf::take_drawn();
    assert!(sidebar > 0 && rows >= sidebar * (CHANNELS - 100), "{rows}");
}

/// Each step of a drag is only written down for the next launch.
#[gpui_kit::test]
fn moving_the_window_draws_nothing(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.settle();
    for step in 1..=5 {
        scene.cx.simulate_move(point(px(step as f32 * 10.), px(7.)));
        scene.cx.run_until_parked();
    }
    assert_eq!(crate::perf::take_drawn(), [0; 12]);
    let saved = scene.cx.update(|_, cx| {
        let settings = crate::settings::SettingsStore::global(cx);
        settings.read(cx).get().window
    });
    assert_eq!(saved.map(|saved| (saved.x, saved.y)), Some((50., 7.)));
}

/// A screen reader keeps the whole window when only one part of it draws.
#[gpui_kit::test]
fn a_screen_reader_keeps_what_was_not_drawn_again(cx: &mut TestAppContext) {
    let mut scene = Scene::new(cx);
    scene.cx.simulate_accessibility_activation();
    scene.settle();
    let missing = |scene: &mut Scene, when: &str| {
        let tree = scene.cx.update(|window, _| window.debug_a11y_tree_json());
        let tree = tree.expect("a screen reader is on");
        for part in ["general", "message 39"] {
            assert!(tree.contains(part), "{part} is gone {when}");
        }
    };
    missing(&mut scene, "at first");
    scene.view.update(scene.cx, |this, cx| {
        this.sidebar.update(cx, |_, cx| cx.notify());
    });
    scene.cx.run_until_parked();
    missing(&mut scene, "after the sidebar drew");
    scene.view.update(scene.cx, |_, cx| cx.notify());
    scene.cx.run_until_parked();
    missing(&mut scene, "after the window drew");
}
