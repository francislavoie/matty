//! What the window keeps and lets go of as channels, sign-ins and the
//! connection come and go.

use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{Entity, Modifiers, SharedString, TestAppContext, VisualTestContext};
use matty_sync::{ChangeSet, Command, CommandError, Request};

use super::MainWindow;
use super::switch_tests::{launch, launch_over, posts};
use super::thread_unread_tests::in_thread;
use crate::directory::{DirectoryEvent, Like};
use crate::live::tests::{change, channel, section, written};
use crate::login::{LoginEvent, SignInFailure};
use crate::settings;

/// Team t1's sidebar with these public channels, and the private `plans`.
fn sidebar(public: &[&str]) -> ChangeSet {
    let mut rows: Vec<_> = public.iter().map(|id| channel(id, "O", 0, 0)).collect();
    rows.push(channel("plans", "P", 0, 0));
    change::sidebar("t1", [section("c1", rows)])
}

fn comes(view: &Entity<MainWindow>, change: ChangeSet, cx: &mut VisualTestContext) {
    view.update_in(cx, |this, window, cx| this.apply(&change, window, cx));
}

fn open(view: &Entity<MainWindow>, id: &'static str, cx: &mut VisualTestContext) {
    view.update_in(cx, |this, window, cx| {
        this.open_channel(id.into(), window, cx);
        this.apply(&posts(id), window, cx);
    });
}

fn back(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Option<SharedString> {
    view.update_in(cx, |this, window, cx| {
        this.go_history(-1, window, cx);
        this.selected_channel.clone()
    })
}

#[gpui_kit::test]
fn back_skips_a_channel_left_or_gone(cx: &mut TestAppContext) {
    let (view, _sender, cx) = launch(cx);
    comes(&view, sidebar(&["town", "general", "design"]), cx);
    open(&view, "town", cx);
    open(&view, "general", cx);
    open(&view, "design", cx);
    // Left here, and sync has not dropped its row yet.
    view.update_in(cx, |this, window, cx| {
        this.leave_channel("general".into(), window, cx)
    });
    assert_eq!(back(&view, cx).as_deref(), Some("town"));

    open(&view, "design", cx);
    open(&view, "plans", cx);
    // Gone from the sidebar with no word of why.
    comes(&view, sidebar(&["town"]), cx);
    assert_eq!(back(&view, cx).as_deref(), Some("town"));
}

#[gpui_kit::test]
fn the_second_pane_closes_once_the_user_is_out_of_its_channel(cx: &mut TestAppContext) {
    let (view, _sender, cx) = launch(cx);
    let split = |view: &Entity<MainWindow>, cx: &mut VisualTestContext| {
        view.update(cx, |this, cx| this.split_for_tests(cx).map(|(id, _)| id))
    };
    let removed = ChangeSet::RemovedFromChannel {
        channel_id: "general".into(),
        name: "general".into(),
        remover_id: "ada".into(),
    };
    let left = ChangeSet::LeftChannel {
        channel_id: "general".into(),
    };
    for gone in [removed, left] {
        open(&view, "town", cx);
        view.update_in(cx, |this, window, cx| {
            this.open_in_split("general".into(), window, cx)
        });
        assert_eq!(split(&view, cx).as_deref(), Some("general"));
        comes(&view, gone, cx);
        assert_eq!(split(&view, cx), None);
        view.update(cx, |this, _| {
            assert_eq!(this.selected_channel.as_deref(), Some("town"));
        });
    }
}

#[gpui_kit::test]
fn a_closed_thread_reopens_from_another_team(cx: &mut TestAppContext) {
    let first = [
        change::unreads(&["t1", "t2"]),
        sidebar(&["town"]),
        change::sidebar("t2", [section("c2", vec![channel("other", "O", 0, 0)])]),
    ];
    let (view, _sender, _engine, cx) = launch_over(None, &first, cx);
    open(&view, "town", cx);
    view.update_in(cx, |this, window, cx| {
        this.open_thread("town-1".into(), cx);
        this.show_team("t2".into(), window, cx);
        this.open_channel("other".into(), window, cx);
        this.right_pane_open = false;
        this.reopen_thread(window, cx);
        assert_eq!(this.selected_channel.as_deref(), Some("town"));
        assert!(this.right_pane_open);
        assert_eq!(this.recent_threads[0].channel, "town");
    });
}

/// The quick switcher finds a recent thread of another team.
#[gpui_kit::test]
fn the_switcher_lists_threads_of_other_teams(cx: &mut TestAppContext) {
    let first = [
        change::unreads(&["t1", "t2"]),
        sidebar(&["town"]),
        change::sidebar("t2", [section("c2", vec![channel("other", "O", 0, 0)])]),
    ];
    let (view, _sender, _engine, cx) = launch_over(None, &first, cx);
    open(&view, "town", cx);
    view.update_in(cx, |this, window, cx| {
        this.open_thread("town-1".into(), cx);
        this.recent_threads[0].excerpt = "Launch plan".into();
        this.right_pane_open = false;
        this.show_team("t2".into(), window, cx);
        this.open_channel("other".into(), window, cx);
        let threads = this.elsewhere(cx).threads;
        let [thread] = &threads[..] else {
            panic!("{threads:?}");
        };
        assert_eq!(thread.channel_name, "town");
        let pick = crate::switcher::SwitcherEvent::OpenThread {
            channel: thread.channel.clone(),
            root: thread.root.clone(),
        };
        this.on_switcher_event(&pick, window, cx);
        assert_eq!(this.selected_channel.as_deref(), Some("town"));
        assert!(this.right_pane_open);
    });
}

/// The header and category commands sent for a channel made like another.
fn dressed(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<String> {
    view.update(cx, |this, _| {
        let sent = this.live.as_ref().unwrap().sent.borrow();
        sent.iter()
            .flat_map(|command| match command {
                Command::Request(Request::PatchChannel { channel_id, .. }) => {
                    vec![channel_id.clone()]
                }
                Command::MoveToCategory { channel_ids, .. } => channel_ids.clone(),
                _ => Vec::new(),
            })
            .collect()
    })
}

#[gpui_kit::test]
fn a_channel_like_another_never_changes_one_that_was_there(cx: &mut TestAppContext) {
    let (view, _sender, cx) = launch(cx);
    let create = |view: &Entity<MainWindow>, url: &'static str, cx: &mut VisualTestContext| {
        view.update_in(cx, |this, window, cx| {
            let browse = this.browse.clone();
            let like = Like {
                name: "town".into(),
                header: Some("Standup at 9".into()),
                purpose: None,
                private: false,
                category: Some("c1".into()),
            };
            let event = DirectoryEvent::Create {
                url: url.into(),
                name: url.into(),
                purpose: None,
                private: false,
                like: Some(like),
            };
            this.on_directory_event(&browse, &event, window, cx);
        });
    };
    // Taken: the sidebar changes both before and after the server says so.
    create(&view, "general", cx);
    comes(&view, sidebar(&["town", "general"]), cx);
    comes(
        &view,
        ChangeSet::Failed(CommandError::Server {
            action: "create channel",
            target: "general".into(),
            error: "A channel with that name already exists.".into(),
        }),
        cx,
    );
    comes(&view, sidebar(&["general", "town"]), cx);
    // Joined or opened later, it stays as it is.
    let ready = |id: &str| ChangeSet::ChannelReady {
        channel_id: id.into(),
        people: Vec::new(),
    };
    comes(&view, ready("general"), cx);
    assert!(dressed(&view, cx).is_empty());

    create(&view, "launch", cx);
    comes(&view, ready("launch"), cx);
    comes(&view, sidebar(&["town", "general", "launch"]), cx);
    assert_eq!(dressed(&view, cx), ["launch", "launch"]);
}

/// The end of a category's mute is kept until the server that has the
/// category is shown, since only that one can unmute it.
#[gpui_kit::test]
fn another_servers_category_mute_waits_for_its_server(cx: &mut TestAppContext) {
    let (view, _sender, cx) = launch(cx);
    let mutes = |cx: &mut VisualTestContext| {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(61));
        cx.run_until_parked();
        cx.update(|_, cx| {
            let mutes = settings::get(cx).category_mutes.iter();
            mutes.map(|(id, _)| id.clone()).collect::<Vec<_>>()
        })
    };
    view.update(cx, |this, cx| {
        settings::change(cx, |s| {
            s.category_mutes = vec![("c1".into(), 1), ("elsewhere".into(), 1)]
        });
        this.time_next_unmute(cx);
    });
    assert_eq!(mutes(cx), ["elsewhere"]);
    let theirs = section("elsewhere", vec![channel("town", "O", 0, 0)]);
    comes(&view, change::sidebar("t1", [theirs]), cx);
    assert!(mutes(cx).is_empty());
}

/// A private channel's message found by search, in a channel not opened:
/// it goes back only into that channel, as the official client has it.
#[gpui_kit::test]
fn a_private_message_found_by_search_forwards_into_its_channel(cx: &mut TestAppContext) {
    let (view, _sender, cx) = launch(cx);
    comes(&view, sidebar(&["town", "general"]), cx);
    open(&view, "town", cx);
    view.update_in(cx, |this, window, cx| {
        this.search("roadmap".into(), window, cx);
        let found = vec![written("plans-1", "plans", "ada", "The roadmap")];
        let results = change::search(this.live.as_ref().unwrap(), 0, found, false);
        this.apply(&results, window, cx);
        // Another server gets its words, which only the results hold.
        assert!(this.post_on_screen("plans-1", cx).is_some());
        this.start_forward("plans-1".into(), window, cx);
    });
    cx.executor().advance_clock(super::MENU_CLOSED);
    cx.run_until_parked();
    view.update(cx, |this, cx| {
        assert!(this.forward.read(cx).handle.is_open());
    });
}

/// Cancel and Change server end a sign-in on its way: its answer neither
/// signs in nor shows on the card.
#[gpui_kit::test]
fn leaving_the_sign_in_card_step_ends_the_sign_in(cx: &mut TestAppContext) {
    let (view, _sender, cx) = launch(cx);
    for leave in [LoginEvent::ChangeServer, LoginEvent::Cancel] {
        let cancels = leave == LoginEvent::Cancel;
        let (answer, answered) = async_channel::bounded(1);
        let card = view.update_in(cx, |this, window, cx| {
            this.login = None;
            this.add_server(None, window, cx);
            let card = this.login.clone().unwrap();
            let mut model = card.read(cx).model().clone();
            model.busy = true;
            card.update(cx, |card, cx| card.set_model(model, window, cx));
            let signing_in = async move { Err(answered.recv().await.unwrap()) };
            let server = "https://beta.example.com".to_owned();
            this.finish_sign_in(server, signing_in, &card, window, cx);
            card
        });
        cx.run_until_parked();
        view.update_in(cx, |this, window, cx| {
            MainWindow::on_login_event(this, &card, &leave, window, cx)
        });
        // Not sent when nothing waits for it any more.
        answer
            .try_send(SignInFailure::Message("Too late".into()))
            .ok();
        cx.run_until_parked();
        assert!(answer.is_closed(), "still signing in, cancelled: {cancels}");
        card.update(cx, |card, _| {
            assert_eq!(card.model().error, None);
            assert!(cancels || !card.model().busy);
        });
    }
}

#[gpui_kit::test]
fn an_expired_session_keeps_every_reminder(cx: &mut TestAppContext) {
    let (view, _sender, cx) = launch(cx);
    let nudge = |account: &str| crate::nudges::Nudge {
        post_id: format!("{account}-p1"),
        channel_id: "general".into(),
        account: account.into(),
        thread: "p1".into(),
        direct: false,
        excerpt: "Lunch?".into(),
        armed_ms: 0,
        due_ms: i64::MAX,
        awaited: Vec::new(),
    };
    view.update_in(cx, |this, window, cx| {
        // With no saved account, so the card checks no server.
        settings::change(cx, |s| s.nudges = vec![nudge("alpha"), nudge("beta")]);
        this.session_expired(window, cx);
        assert_eq!(settings::get(cx).nudges.len(), 2);
    });
}

#[gpui_kit::test]
fn the_threads_view_follows_the_connection(cx: &mut TestAppContext) {
    let (view, _engine, cx) = in_thread(cx);
    view.update(cx, |this, cx| {
        this.set_connection(super::ConnectionState::Offline, cx);
        let detail = this.threads.read(cx).detail().read(cx);
        assert!(detail.away && detail.offline);
        this.set_connection(super::ConnectionState::Online, cx);
        let detail = this.threads.read(cx).detail().read(cx);
        assert!(!detail.away && !detail.offline);
    });
}

/// Presses the button named `label` in the window.
fn press(label: &str, cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(400));
    }
    let at = cx.update(|window, _| window.find_all_by_label(label)[0].bounds().center());
    cx.simulate_mouse_move(at, None, Modifiers::none());
    cx.simulate_click(at, Modifiers::none());
    cx.run_until_parked();
}

#[gpui_kit::test]
fn undo_puts_back_a_saved_messages_date_and_note(cx: &mut TestAppContext) {
    use crate::{saved_done, user_notes};
    let (view, _sender, cx) = launch(cx);
    open(&view, "town", cx);
    let day = jiff::civil::date(2027, 1, 4);
    let kept = [
        user_notes::preference(&user_notes::due_key("town-1"), &day.to_string()),
        user_notes::preference(&user_notes::saved_key("town-1"), "Reply first"),
    ];
    view.update_in(cx, |this, _, cx| {
        user_notes::load(&kept, cx);
        saved_done::load(&[], cx);
        this.offer_undo_listing("town-1".into(), super::Listing::Saved, cx);
    });
    comes(
        &view,
        ChangeSet::Saved(vec!["town-1".to_owned()].into()),
        cx,
    );
    comes(&view, ChangeSet::Saved(Vec::new().into()), cx);
    view.update(cx, |_, cx| {
        assert_eq!(user_notes::due("town-1", cx), None, "unsaving clears it");
    });
    let undo = crate::t!("pane-undo").to_string();
    press(&undo, cx);
    comes(
        &view,
        ChangeSet::Saved(vec!["town-1".to_owned()].into()),
        cx,
    );
    view.update(cx, |_, cx| {
        assert_eq!(user_notes::due("town-1", cx), Some(day));
        let note = user_notes::stored(&user_notes::saved_key("town-1"), cx);
        assert_eq!(note.as_deref(), Some("Reply first"));
    });
}

/// Each of these covers the transcript, so a message that arrives behind
/// it stays unread.
#[gpui_kit::test]
fn every_dialog_counts_as_covering_the_channel(cx: &mut TestAppContext) {
    type Open = fn(&mut MainWindow, &mut gpui_kit::Window, &mut gpui_kit::Context<MainWindow>);
    let dialogs: [(&str, Open); 5] = [
        ("security", |this, window, cx| {
            this.security
                .update(cx, |view, cx| view.open(true, None, false, window, cx))
        }),
        ("profile", |this, window, cx| {
            this.profile_editor
                .update(cx, |view, cx| view.open(Default::default(), window, cx))
        }),
        ("emoji", |this, window, cx| {
            this.emoji_manager
                .update(cx, |view, cx| view.open("me".into(), false, window, cx))
        }),
        ("category name", |this, window, cx| {
            this.categories
                .update(cx, |view, cx| view.create(None, window, cx))
        }),
        ("category delete", |this, window, cx| {
            this.categories.update(cx, |view, cx| {
                view.delete("c1".into(), "Work".into(), window, cx)
            })
        }),
    ];
    let (view, _sender, cx) = launch(cx);
    for (name, open) in dialogs {
        view.update_in(cx, |this, window, cx| {
            assert!(!this.transcript_covered(cx), "before {name}");
            open(this, window, cx);
            assert!(this.transcript_covered(cx), "{name}");
        });
        cx.run_until_parked();
        cx.simulate_keystrokes("escape");
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn integrations_says_when_the_server_was_not_reached(cx: &mut TestAppContext) {
    let (view, _sender, cx) = launch(cx);
    view.update_in(cx, |this, window, cx| {
        this.open_integrations("t1".into(), window, cx);
        let offline = CommandError::Offline {
            action: "list integrations",
        };
        this.apply(&ChangeSet::Failed(offline), window, cx);
        assert!(this.integrations.read(cx).error_for_tests().is_some());
    });
}
