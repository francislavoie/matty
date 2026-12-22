//! Switching to a channel whose posts sync hasn't sent yet ([`super::PendingOpen`]).

use std::sync::Arc;

use matty_sync::ChangeSet;

use super::MainWindow;
use crate::live::tests::{channel, section, team};

/// A main window over an account's cache with team t1's `town`, read, and
/// `general`, unread, and the queue it reads sync's change sets from, which
/// the test fills: the engine's own thread would wake the window at any
/// time.
fn launch(
    cx: &mut gpui_kit::TestAppContext,
) -> (
    gpui_kit::Entity<MainWindow>,
    async_channel::Sender<ChangeSet>,
    &mut gpui_kit::VisualTestContext,
) {
    let (view, sender, _, cx) = launch_with_engine(cx);
    (view, sender, cx)
}

/// [`launch`], with the change sets the sync engine itself publishes, for
/// a test to see where a send went. The cache knows the user, so the
/// engine queues sends rather than refusing them.
pub(super) fn launch_with_engine(
    cx: &mut gpui_kit::TestAppContext,
) -> (
    gpui_kit::Entity<MainWindow>,
    async_channel::Sender<ChangeSet>,
    async_channel::Receiver<ChangeSet>,
    &mut gpui_kit::VisualTestContext,
) {
    cx.update(crate::test_support::init);
    let (view, cx) = cx.add_window_view(MainWindow::new);
    let dir = tempfile::tempdir().unwrap();
    let account = crate::settings::SavedAccount {
        server: "http://localhost".into(),
        user_id: "me".into(),
        username: "me".into(),
        display_name: "Me".into(),
        ..Default::default()
    };
    let (sender, changes) = async_channel::unbounded();
    let path = dir.path().join("account.sqlite");
    {
        let store = matty_store::Store::open(&path).unwrap();
        matty_store::posts::set_cursor(store.conn(), "me", "me").unwrap();
    }
    let mut published = None;
    view.update_in(cx, |this, window, cx| {
        // Past sign-in, so the channel and its composer are on screen.
        this.login = None;
        let (live, engine) = crate::live::Live::start(path, &account).unwrap();
        published = Some(engine);
        this.run_live(&account, Ok((live, changes)), window, cx);
        for change in [
            ChangeSet::Unreads {
                teams: Arc::from(vec![team("t1")]),
            },
            ChangeSet::Sidebar {
                team_id: "t1".into(),
                sections: Arc::from(vec![section(
                    "c1",
                    vec![channel("town", "O", 0, 0), channel("general", "O", 1, 0)],
                )]),
            },
        ] {
            this.apply(&change, window, cx);
        }
    });
    // The engine may still be opening the file; let the folder outlive it.
    std::mem::forget(dir);
    (view, sender, published.unwrap(), cx)
}

/// The channels the engine queued sends for, waiting a few seconds for
/// the first; none when nothing was sent.
fn sent_to(engine: &async_channel::Receiver<ChangeSet>) -> Vec<String> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut channels = Vec::new();
    while channels.is_empty() && std::time::Instant::now() < deadline {
        while let Ok(change) = engine.try_recv() {
            if let ChangeSet::Outbox { channel_id, sends } = change
                && !sends.is_empty()
            {
                channels.push(channel_id);
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    channels
}

/// Types `text` into the visible composer, as the user does, and returns
/// what it then holds.
fn type_in_composer(
    view: &gpui_kit::Entity<MainWindow>,
    text: &str,
    cx: &mut gpui_kit::VisualTestContext,
) -> String {
    use gpui_kit::Focusable as _;
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let composer = view.update(cx, |this, cx| {
        this.channel.read(cx).composer_for_tests().clone()
    });
    cx.update(|window, cx| {
        let input = composer.read(cx).input().clone();
        input.read(cx).focus_handle(cx).focus(window, cx);
    });
    cx.simulate_input(text);
    cx.update(|_, cx| composer.read(cx).value(cx).to_string())
}

fn draft(
    view: &gpui_kit::Entity<MainWindow>,
    channel: &str,
    cx: &mut gpui_kit::VisualTestContext,
) -> String {
    view.update(cx, |_, cx| {
        crate::composer_draft::DraftBook::get(
            cx,
            &crate::composer_draft::DraftKey::channel(channel),
        )
        .map(|kept| kept.text.to_string())
        .unwrap_or_default()
    })
}

/// Sync's posts for `channel`: one from Ada.
pub(super) fn posts(channel: &str) -> ChangeSet {
    ChangeSet::Posts {
        channel_id: channel.into(),
        posts: Arc::from(vec![matty_api::models::Post {
            id: format!("{channel}-1"),
            channel_id: channel.into(),
            user_id: "ada".into(),
            message: format!("hello from {channel}"),
            create_at: 1_700_000_000_000,
            ..Default::default()
        }]),
    }
}

/// The channel the view shows, and how many posts.
fn shown(
    view: &gpui_kit::Entity<MainWindow>,
    cx: &mut gpui_kit::VisualTestContext,
) -> (String, usize) {
    view.update(cx, |this, cx| {
        this.channel
            .read(cx)
            .model()
            .map(|model| (model.id.to_string(), model.posts.len()))
            .unwrap_or_default()
    })
}

/// Opens `town` and shows its posts.
fn in_town(view: &gpui_kit::Entity<MainWindow>, cx: &mut gpui_kit::VisualTestContext) {
    view.update_in(cx, |this, window, cx| {
        this.show_channel("town".into(), window, cx);
        this.apply(&posts("town"), window, cx);
    });
    assert_eq!(shown(view, cx), ("town".into(), 1));
}

/// Switching to a channel sync hasn't sent keeps the previous one on
/// screen instead of an empty transcript, and shows the new one whole in
/// the update its posts come in. The switch takes nothing from sync's
/// queue and waits for nothing: however much else sync is sending, the
/// window goes on applying it as it comes.
#[gpui_kit::test]
fn a_switch_keeps_the_last_channel_until_the_new_posts_come(cx: &mut gpui_kit::TestAppContext) {
    let (view, sender, cx) = launch(cx);
    in_town(&view, cx);
    // Steady traffic, queued before the switch.
    for _ in 0..500 {
        sender
            .try_send(ChangeSet::Presence(Arc::from(vec![])))
            .unwrap();
    }
    view.update_in(cx, |this, window, cx| {
        this.show_channel("general".into(), window, cx);
    });
    assert_eq!(sender.len(), 500, "the switch took change sets itself");
    assert_eq!(shown(&view, cx), ("town".into(), 1), "town stays on screen");
    // What sync says of general meanwhile waits for its model.
    view.update_in(cx, |this, window, cx| {
        this.apply(
            &ChangeSet::History {
                channel_id: "general".into(),
                at_start: true,
                at_end: true,
                failed: false,
            },
            window,
            cx,
        );
        this.apply(&posts("general"), window, cx);
    });
    assert_eq!(shown(&view, cx), ("general".into(), 1));
    assert!(view.read_with(cx, |this, _| this.pending_open.is_none()));
}

/// Without the new channel's posts in time, it shows with its loading
/// rows; they replace them when they come.
#[gpui_kit::test]
fn a_switch_shows_the_loading_rows_if_the_posts_take_long(cx: &mut gpui_kit::TestAppContext) {
    let (view, _sender, cx) = launch(cx);
    in_town(&view, cx);
    view.update_in(cx, |this, window, cx| {
        this.show_channel("general".into(), window, cx);
    });
    assert_eq!(shown(&view, cx).0, "town");
    cx.executor().advance_clock(super::OPEN_HOLD);
    cx.run_until_parked();
    let loading = view.update(cx, |this, cx| {
        this.channel
            .read(cx)
            .model()
            .map(|model| (model.id.to_string(), model.loading))
    });
    assert_eq!(loading, Some(("general".into(), true)));
    view.update_in(cx, |this, window, cx| {
        this.apply(&posts("general"), window, cx)
    });
    assert_eq!(shown(&view, cx), ("general".into(), 1));
}

/// Back to a channel shown before, nothing waits: its messages show at
/// once.
#[gpui_kit::test]
fn a_channel_shown_before_switches_at_once(cx: &mut gpui_kit::TestAppContext) {
    let (view, _sender, cx) = launch(cx);
    in_town(&view, cx);
    view.update_in(cx, |this, window, cx| {
        this.show_channel("general".into(), window, cx);
        this.apply(&posts("general"), window, cx);
        this.show_channel("town".into(), window, cx);
    });
    assert_eq!(shown(&view, cx), ("town".into(), 1));
}

/// Enter pressed while a switch holds the previous channel on screen sends
/// what that channel's composer holds to that channel, the one on screen,
/// never to the channel the sidebar already moved to, whose draft stays as
/// it was.
#[gpui_kit::test]
fn enter_during_a_held_switch_sends_to_the_channel_on_screen(cx: &mut gpui_kit::TestAppContext) {
    let (view, _sender, engine, cx) = launch_with_engine(cx);
    in_town(&view, cx);
    assert_eq!(type_in_composer(&view, "for town", cx), "for town");
    view.update_in(cx, |this, window, cx| {
        this.show_channel("general".into(), window, cx);
    });
    assert_eq!(shown(&view, cx).0, "town", "the switch is held");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(sent_to(&engine), ["town"]);
    assert_eq!(
        draft(&view, "general", cx),
        "",
        "general's draft was touched"
    );
}

/// Once the hold gives up and shows the new channel's loading rows, its
/// composer is on screen, and Enter sends to it.
#[gpui_kit::test]
fn enter_after_the_hold_times_out_sends_to_the_new_channel(cx: &mut gpui_kit::TestAppContext) {
    let (view, _sender, engine, cx) = launch_with_engine(cx);
    in_town(&view, cx);
    view.update_in(cx, |this, window, cx| {
        this.show_channel("general".into(), window, cx);
    });
    cx.executor().advance_clock(super::OPEN_HOLD);
    cx.run_until_parked();
    assert_eq!(shown(&view, cx).0, "general");
    assert_eq!(type_in_composer(&view, "for general", cx), "for general");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(sent_to(&engine), ["general"]);
}

/// Text typed while a switch is held is the shown channel's draft, and
/// stays with it when the new channel replaces it.
#[gpui_kit::test]
fn a_draft_typed_during_a_held_switch_stays_with_its_channel(cx: &mut gpui_kit::TestAppContext) {
    let (view, _sender, cx) = launch(cx);
    in_town(&view, cx);
    view.update_in(cx, |this, window, cx| {
        this.show_channel("general".into(), window, cx);
    });
    assert_eq!(type_in_composer(&view, "still town", cx), "still town");
    // Saved after its pause, which outlasts the hold: general then shows
    // its loading rows, and later its posts.
    cx.executor()
        .advance_clock(crate::composer_draft::SAVE_PAUSE.max(super::OPEN_HOLD));
    cx.run_until_parked();
    assert_eq!(draft(&view, "town", cx), "still town");
    view.update_in(cx, |this, window, cx| {
        this.apply(&posts("general"), window, cx)
    });
    cx.run_until_parked();
    assert_eq!(shown(&view, cx), ("general".into(), 1));
    assert_eq!(draft(&view, "town", cx), "still town");
    assert_eq!(draft(&view, "general", cx), "");
}

/// A draft set aside while a switch holds the previous channel on screen
/// is that channel's text, so it is kept for that channel, and sending it
/// later sends it there.
#[gpui_kit::test]
fn a_draft_set_aside_during_a_held_switch_belongs_to_the_channel_on_screen(
    cx: &mut gpui_kit::TestAppContext,
) {
    let (view, _sender, engine, cx) = launch_with_engine(cx);
    in_town(&view, cx);
    view.update(cx, |this, cx| {
        this.settings.update(cx, |store, cx| {
            store.update(cx, |settings| {
                settings.account = Some(crate::settings::SavedAccount {
                    server: "http://localhost".into(),
                    user_id: "me".into(),
                    ..Default::default()
                });
            })
        })
    });
    view.update_in(cx, |this, window, cx| {
        this.show_channel("general".into(), window, cx);
    });
    assert_eq!(shown(&view, cx).0, "town", "the switch is held");
    view.update(cx, |this, cx| {
        this.channel.update(cx, |_, cx| {
            cx.emit(crate::channel::ChannelEvent::SetDraftAside(
                "for later".into(),
            ))
        })
    });
    cx.run_until_parked();
    let (channel, at) = view
        .update(cx, |this, cx| {
            this.settings
                .read(cx)
                .get()
                .drafts_aside
                .last()
                .map(|draft| (draft.channel_id.clone(), draft.at))
        })
        .expect("it was set aside");
    assert_eq!(channel, "town");
    let draft = crate::drafts::Draft {
        channel_id: channel.into(),
        channel_name: Default::default(),
        direct: false,
        thread_root: None,
        body: "for later".into(),
        updated: Default::default(),
        stale: false,
        aside: Some(at),
    };
    view.update(cx, |this, cx| this.drop_aside(&draft, true, cx));
    cx.run_until_parked();
    assert_eq!(sent_to(&engine), ["town"]);
}

/// A notification's jump to a post in a channel sync hasn't sent doesn't
/// wait behind the held switch: the channel shows at once and takes the
/// jump, which lands on the post once its messages come. The channel that
/// was on screen is never asked for the post.
#[gpui_kit::test]
fn a_notification_jump_lands_in_its_channel_not_the_one_on_screen(
    cx: &mut gpui_kit::TestAppContext,
) {
    let (view, _sender, cx) = launch(cx);
    in_town(&view, cx);
    let missing = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    view.update(cx, |this, cx| {
        let missing = missing.clone();
        let channel = this.channel.clone();
        cx.subscribe(
            &channel,
            move |_, view, event: &crate::channel::ChannelEvent, cx| {
                if let crate::channel::ChannelEvent::JumpMissing(_) = event {
                    let shown = view.read(cx).model().map(|model| model.id.to_string());
                    missing.borrow_mut().push(shown.unwrap_or_default());
                }
            },
        )
        .detach();
    });
    view.update_in(cx, |this, window, cx| {
        this.open_notification(
            matty_notify::Clicked {
                channel_id: "general".into(),
                post_id: "general-1".into(),
                root_id: String::new(),
                activation_token: None,
            },
            window,
            cx,
        );
    });
    assert_eq!(
        shown(&view, cx).0,
        "general",
        "an explicit jump doesn't wait"
    );
    view.update_in(cx, |this, window, cx| {
        this.apply(&posts("general"), window, cx)
    });
    cx.run_until_parked();
    let (pending, asked, permalink) =
        view.update(cx, |this, cx| this.channel.read(cx).jump_for_tests());
    assert_eq!(pending, None, "the jump landed");
    assert_eq!(asked, None, "nothing is left asked of sync");
    assert_eq!(permalink.as_deref(), Some("general-1"));
    assert!(
        !missing.borrow().iter().any(|channel| channel == "town"),
        "town was asked for general's post: {:?}",
        missing.borrow()
    );
}

/// What a channel info menu or button tells the server names the channel
/// it was drawn for. Fired from town's info while a switch to general is
/// held, and again from a stale menu once general shows, a member, admin
/// or unarchive command goes to town, never to general.
#[gpui_kit::test]
fn a_channel_info_action_never_reaches_the_channel_switched_to(cx: &mut gpui_kit::TestAppContext) {
    use crate::right_pane::RightPaneEvent;
    use matty_sync::Command;
    let (view, _sender, cx) = launch(cx);
    in_town(&view, cx);
    let fire = |cx: &mut gpui_kit::VisualTestContext| {
        view.update(cx, |this, cx| {
            this.right_pane.update(cx, |_, cx| {
                cx.emit(RightPaneEvent::RemoveMember {
                    channel_id: "town".into(),
                    user_id: "ada".into(),
                });
                cx.emit(RightPaneEvent::SetChannelAdmin {
                    channel_id: "town".into(),
                    user_id: "ada".into(),
                    admin: true,
                });
                cx.emit(RightPaneEvent::Unarchive("town".into()));
            })
        });
        cx.run_until_parked();
    };
    view.update_in(cx, |this, window, cx| {
        this.show_channel("general".into(), window, cx);
    });
    assert_eq!(shown(&view, cx).0, "town", "the switch is held");
    fire(cx);
    view.update_in(cx, |this, window, cx| {
        this.apply(&posts("general"), window, cx)
    });
    assert_eq!(shown(&view, cx).0, "general");
    fire(cx);
    let targets: Vec<String> = view.update(cx, |this, _| {
        this.live
            .as_ref()
            .unwrap()
            .sent
            .borrow()
            .iter()
            .filter_map(|command| match command {
                Command::RemoveMember { channel_id, .. }
                | Command::SetChannelAdmin { channel_id, .. }
                | Command::UnarchiveChannel { channel_id } => Some(channel_id.clone()),
                _ => None,
            })
            .collect()
    });
    assert_eq!(targets.len(), 6, "{targets:?}");
    assert!(
        targets.iter().all(|channel| channel == "town"),
        "{targets:?}"
    );
}
