//! What split view's second pane and the pop-out windows leave to the main
//! window (`Ask::Channel`): it is done for their channel, never the main
//! pane's, and typed text is never lost.

use crate::window_host::WindowHost as _;

use gpui_kit::{
    AppContext as _, Entity, Focusable as _, SharedString, TestAppContext, VisualTestContext,
    WindowHandle,
};
use matty_sync::{ChangeSet, Command, CommandError, Request, UploadState};

use super::MainWindow;
use super::switch_tests::{launch_with_engine, posts};
use crate::attachments::UploadSource;
use crate::channel::{ChannelEvent, ChannelView};
use crate::fields::TextEntity as _;
use crate::live::Live;
use crate::live::tests::{change, channel, section, user};
use crate::popout::{Host, PopOutView, Target};
use crate::right_pane::RightPaneEvent;
use crate::settings::{SavedAccount, Settings};
use crate::surface::PostEvent;
use crate::surface::PostHost as _;

const HERE: &str = "http://localhost";
const ELSEWHERE: &str = "http://elsewhere";

fn account(server: &str) -> SavedAccount {
    SavedAccount {
        server: server.into(),
        user_id: "me".into(),
        name: server.into(),
        ..Default::default()
    }
}

/// `town`, `general` and a direct message with Ada, who is not online.
fn sidebar() -> [ChangeSet; 2] {
    let ada = user("u-ada", "ada");
    let mut direct = channel("ada", "D", 0, 0);
    direct.dm_user_id = Some(ada.id.clone());
    direct.dm_user = Some(ada.clone());
    [
        change::users([ada]),
        change::sidebar(
            "t1",
            [section(
                "c1",
                vec![
                    channel("town", "O", 0, 0),
                    channel("general", "O", 0, 0),
                    direct,
                ],
            )],
        ),
    ]
}

/// The main window on `town`, signed in to one of two saved servers.
fn in_town(cx: &mut TestAppContext) -> (Entity<MainWindow>, &mut VisualTestContext) {
    let (view, _sender, _engine, cx) = launch_with_engine(cx);
    // The queues outlive the test's window.
    std::mem::forget((_sender, _engine));
    view.update_in(cx, |this, window, cx| {
        crate::settings::change(cx, |settings| {
            settings.account = Some(account(HERE));
            settings.servers = vec![account(HERE), account(ELSEWHERE)];
        });
        for change in sidebar() {
            this.apply(&change, window, cx);
        }
        this.show_channel("town".into(), window, cx);
        this.apply(&posts("town"), window, cx);
    });
    cx.run_until_parked();
    (view, cx)
}

/// Split view's second pane on `id`, over a change stream that stays quiet:
/// the engine's own thread would wake the test's executor.
fn split(
    main: &Entity<MainWindow>,
    id: &'static str,
    cx: &mut VisualTestContext,
) -> Entity<ChannelView> {
    let (keep, quiet) = async_channel::unbounded();
    std::mem::forget(keep);
    split_over(main, id, quiet, cx)
}

/// [`split`], with `changes` as what sync sends the pane.
fn split_over(
    main: &Entity<MainWindow>,
    id: &'static str,
    changes: async_channel::Receiver<ChangeSet>,
    cx: &mut VisualTestContext,
) -> Entity<ChannelView> {
    let view = main.update_in(cx, |this, window, cx| {
        let (live, _) = this.live.as_ref().unwrap().fork();
        let pane = cx.new(|cx| {
            PopOutView::new(
                Target::Channel(id.into()),
                HERE.into(),
                Some((live, changes)),
                Host::Split,
                window,
                cx,
            )
        });
        cx.subscribe_in(&pane, window, MainWindow::split_pane_event)
            .detach();
        this.split.pane = Some(pane.clone());
        pane.read(cx).channel_view().unwrap().clone()
    });
    cx.run_until_parked();
    view
}

/// A pop-out of `id` on `server`, with focus.
fn pop_out(
    server: &str,
    id: &'static str,
    cx: &mut VisualTestContext,
) -> (WindowHandle<PopOutView>, Entity<ChannelView>) {
    let dir = tempfile::tempdir().unwrap();
    let (mut live, _changes) = Live::start(dir.path().join("db"), &account(server)).unwrap();
    std::mem::forget(dir);
    live.apply(&change::unreads(&["t1"]));
    for change in sidebar() {
        live.apply(&change);
    }
    let (_keep, quiet) = async_channel::unbounded();
    std::mem::forget(_keep);
    let server = server.to_owned();
    let window = cx.cx.add_window(|window, cx| {
        PopOutView::new(
            Target::Channel(id.into()),
            server,
            Some((live, quiet)),
            Host::Window,
            window,
            cx,
        )
    });
    let view = window
        .update(&mut cx.cx, |pop_out, window, _| {
            window.activate_window();
            pop_out.channel_view().unwrap().clone()
        })
        .unwrap();
    cx.run_until_parked();
    (window, view)
}

fn emit(view: &Entity<ChannelView>, event: ChannelEvent, cx: &mut VisualTestContext) {
    view.update(cx, |_, cx| cx.emit(event));
    cx.run_until_parked();
}

fn settings(cx: &mut VisualTestContext) -> Settings {
    cx.update(|_, cx| crate::settings::get(cx).clone())
}

fn muted(view: &Entity<ChannelView>, cx: &mut VisualTestContext) -> bool {
    view.read_with(cx, |view, _| view.model().unwrap().muted)
}

/// The channels whose mute the main window told its server about.
fn mutes(view: &Entity<MainWindow>, cx: &mut VisualTestContext) -> Vec<String> {
    view.read_with(cx, |this, _| {
        let live = this.live.as_ref().unwrap();
        let sent = live.sent.borrow();
        sent.iter()
            .filter_map(|command| match command {
                matty_sync::Command::Request(Request::SetChannelNotifications {
                    channel_id,
                    ..
                }) => Some(channel_id.clone()),
                _ => None,
            })
            .collect()
    })
}

/// Text typed in `view`'s composer.
fn write(
    view: &Entity<ChannelView>,
    text: &'static str,
    window: gpui_kit::AnyWindowHandle,
    cx: &mut VisualTestContext,
) {
    let composer = view.read_with(cx, |view, _| view.composer_for_tests().clone());
    cx.cx
        .update_window(window, |_, window, cx| composer.set_text(text, window, cx))
        .unwrap();
}

fn written(view: &Entity<ChannelView>, cx: &mut VisualTestContext) -> String {
    let composer = view.read_with(cx, |view, _| view.composer_for_tests().clone());
    composer.read_with(cx, |composer, cx| composer.value(cx).to_string())
}

/// Holds, schedules on this computer, then sets aside, each from the
/// composer as its menu does, and checks where the text went.
fn keeps_text(
    view: &Entity<ChannelView>,
    server: &str,
    window: gpui_kit::AnyWindowHandle,
    cx: &mut VisualTestContext,
) {
    let act = |cx: &mut VisualTestContext,
               act: fn(
        &mut ChannelView,
        &mut gpui_kit::Window,
        &mut gpui_kit::Context<ChannelView>,
    )| {
        cx.cx
            .update_window(window, |_, window, cx| {
                view.update(cx, |view, cx| act(view, window, cx))
            })
            .unwrap();
        cx.run_until_parked();
        assert_eq!(written(view, cx), "", "the composer is free");
    };
    write(view, "when you're back", window, cx);
    act(cx, |view, window, cx| view.hold_for_online(window, cx));
    write(view, "later", window, cx);
    act(cx, |view, window, cx| {
        view.schedule(4_000_000_000_000, window, cx)
    });
    write(view, "not now", window, cx);
    act(cx, |view, window, cx| view.set_draft_aside(window, cx));

    let key = account(server).data_key();
    let settings = settings(cx);
    let held: Vec<_> = settings
        .held_for_online
        .iter()
        .map(|held| {
            assert_eq!(held.account, key);
            assert_eq!(held.channel_id, "ada");
            (held.message.as_str(), held.user_id.as_str(), held.due_ms)
        })
        .collect();
    assert_eq!(
        held,
        [
            ("when you're back", "u-ada", None),
            ("later", "", Some(4_000_000_000_000)),
        ]
    );
    let aside = &settings.drafts_aside;
    assert_eq!(aside.len(), 1);
    assert_eq!(aside[0].account, key);
    assert_eq!(aside[0].channel_id, "ada");
    assert_eq!(aside[0].message, "not now");
}

#[gpui_kit::test]
fn a_mute_in_the_second_pane_is_its_channels(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "general", cx);
    let first = main.read_with(cx, |this, _| this.channel.clone());
    emit(&second, ChannelEvent::SetMuted(true), cx);
    assert_eq!(mutes(&main, cx), ["general"]);
    assert!(muted(&second, cx));
    assert!(!muted(&first, cx));

    // The main pane's own still works, on its own channel.
    emit(&first, ChannelEvent::SetMuted(true), cx);
    assert_eq!(mutes(&main, cx), ["general", "town"]);
    emit(
        &second,
        ChannelEvent::MuteFor(crate::timed_mute::MuteFor::Unmuted),
        cx,
    );
    assert_eq!(mutes(&main, cx).last().map(String::as_str), Some("general"));
}

#[gpui_kit::test]
fn managing_members_in_the_second_pane_shows_its_channel(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "general", cx);
    emit(&second, ChannelEvent::ManageMembers, cx);
    main.read_with(cx, |this, cx| {
        assert!(this.right_pane_open);
        let content = this.right_pane.read(cx).content();
        assert!(matches!(
            content,
            Some(crate::right_pane::RightPaneContent::ChannelInfo(model)) if model.id == "general"
        ));
    });
}

/// The info a second pane opened acts on that pane's channel, and stays on
/// it when the main pane's details change.
#[gpui_kit::test]
fn the_second_panes_info_acts_on_its_channel(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "general", cx);
    let first = main.read_with(cx, |this, _| this.channel.clone());
    emit(&second, ChannelEvent::ManageMembers, cx);
    let info = main.read_with(cx, |this, _| this.right_pane.clone());
    info.update(cx, |_, cx| {
        cx.emit(RightPaneEvent::ToggleMute {
            channel: "general".into(),
            muted: true,
        })
    });
    cx.run_until_parked();
    assert!(muted(&second, cx));
    assert!(!muted(&first, cx));

    main.update(cx, |this, cx| this.refresh_channel_info(cx));
    info.read_with(cx, |pane, _| {
        assert!(matches!(
            pane.content(),
            Some(crate::right_pane::RightPaneContent::ChannelInfo(model)) if model.id == "general"
        ));
    });

    info.update(cx, |_, cx| {
        cx.emit(RightPaneEvent::OpenChannelNotifications("general".into()))
    });
    cx.run_until_parked();
    assert!(second.read_with(cx, |view, cx| view.any_dialog_open(cx)));
    assert!(!first.read_with(cx, |view, cx| view.any_dialog_open(cx)));
}

/// Channel info follows the channel, also to one whose posts are here.
#[gpui_kit::test]
fn channel_info_follows_the_channel(cx: &mut TestAppContext) {
    fn shown(this: &MainWindow, cx: &gpui_kit::App) -> SharedString {
        match this.right_pane.read(cx).content() {
            Some(crate::right_pane::RightPaneContent::ChannelInfo(model)) => model.id.clone(),
            _ => panic!("Channel info is not open"),
        }
    }
    let (main, cx) = in_town(cx);
    main.update_in(cx, |this, window, cx| {
        this.show_channel_info(cx);
        assert_eq!(shown(this, cx), "town");
        this.show_channel("general".into(), window, cx);
        this.apply(&posts("general"), window, cx);
        assert_eq!(shown(this, cx), "general");
        this.show_channel("town".into(), window, cx);
        assert_eq!(this.channel.read(cx).model().unwrap().id, "town");
        assert_eq!(shown(this, cx), "town");
    });
}

fn hold(text: &str) -> ChannelEvent {
    ChannelEvent::HoldForOnline {
        text: text.to_string().into(),
        priority: None,
    }
}

/// The main window sends held messages, so it watches for a person a
/// second pane holds one for.
#[gpui_kit::test]
fn the_main_window_watches_for_whom_a_second_pane_holds_text(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "ada", cx);
    emit(&second, hold("hello"), cx);
    main.read_with(cx, |this, _| {
        let sent = this.live.as_ref().unwrap().sent.borrow();
        assert!(sent.iter().any(|command| matches!(
            command,
            Command::WatchUsers { ids } if ids.iter().any(|id| id == "u-ada")
        )));
    });
}

/// With no room for another held message, the text stays in the composer
/// and the ones waiting stay too.
#[gpui_kit::test]
fn a_full_list_of_held_messages_refuses_one_more(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "ada", cx);
    let hold = |text: String| ChannelEvent::HoldForOnline {
        text: text.into(),
        priority: None,
    };
    for n in 0..crate::send_online::MAX {
        emit(&second, hold(n.to_string()), cx);
    }
    let full = settings(cx).held_for_online;
    emit(&second, hold("one more".into()), cx);
    assert_eq!(settings(cx).held_for_online, full);
    cx.update(|_, cx| {
        let composer = second.read(cx).composer.read(cx);
        assert_eq!(composer.value(cx), "one more");
    });
}

#[gpui_kit::test]
fn a_saved_reply_in_the_second_pane_reaches_the_thread(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "general", cx);
    emit(
        &second,
        ChannelEvent::ReplyWith {
            root: "p1".into(),
            text: "On it".into(),
        },
        cx,
    );
    main.read_with(cx, |this, cx| {
        assert!(this.right_pane_open);
        assert_eq!(
            this.right_pane.read(cx).reply_with_for_tests(),
            Some(&("p1".into(), "On it".to_owned()))
        );
    });
}

#[gpui_kit::test]
fn text_kept_in_the_second_pane_is_its_channels(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "ada", cx);
    let window = cx.update(|window, _| window.window_handle());
    keeps_text(&second, HERE, window, cx);
}

#[gpui_kit::test]
fn text_kept_in_a_pop_out_is_its_channels_and_servers(cx: &mut TestAppContext) {
    let (_main, cx) = in_town(cx);
    let (window, view) = pop_out(ELSEWHERE, "ada", cx);
    keeps_text(&view, ELSEWHERE, window.into(), cx);
    let active = cx.update(|_, cx| cx.active_window()).unwrap();
    assert_eq!(active.window_id(), window.window_id(), "focus stays here");
}

/// Quitting in the middle of a sentence keeps it, in the main window and in
/// a second pane: typing saves only after a pause.
#[gpui_kit::test]
fn quitting_saves_what_was_just_typed(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "general", cx);
    let window = cx.update(|window, _| window.window_handle());
    let first = main.read_with(cx, |this, _| this.channel.clone());
    write(&first, "half a thought", window, cx);
    write(&second, "another half", window, cx);
    let drafts = |command: &Command| match command {
        Command::SaveDraft {
            channel_id,
            message,
            ..
        } => Some(format!("{channel_id}: {message}")),
        _ => None,
    };
    let (kept, pane) = main.update(cx, |this, cx| {
        drop(this.save_drafts_on_quit(cx));
        let sent = this.live.as_ref().unwrap().sent.borrow();
        let kept: Vec<_> = sent.iter().filter_map(drafts).collect();
        (kept, this.split.pane.clone().unwrap())
    });
    assert_eq!(kept, ["town: half a thought"]);
    let kept = pane.update(cx, |pane, cx| {
        drop(pane.save_draft_on_quit(cx));
        pane.sent_for_tests(drafts)
    });
    assert_eq!(kept, ["general: another half"]);
}

/// Held messages go from a pop-out of another server over its own sync,
/// and the one taken back leaves the list.
#[gpui_kit::test]
fn held_messages_answer_in_a_pop_out_of_another_server(cx: &mut TestAppContext) {
    let (_main, cx) = in_town(cx);
    let (window, view) = pop_out(ELSEWHERE, "ada", cx);
    for text in ["one", "two"] {
        emit(&view, hold(text), cx);
    }
    emit(&view, ChannelEvent::CancelHeld, cx);
    let held = settings(cx).held_for_online;
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].message, "one");
    let urgent = matty_api::models::PostPriority {
        priority: "urgent".into(),
        ..Default::default()
    };
    cx.update(|_, cx| {
        crate::settings::change(cx, |settings| {
            settings.held_for_online[0].priority = Some(urgent)
        })
    });
    emit(&view, ChannelEvent::SendHeldNow, cx);
    assert!(settings(cx).held_for_online.is_empty());
    let sent = window
        .read_with(&cx.cx, |pop_out, _| {
            pop_out.sent_for_tests(|command| match command {
                Command::SendPost {
                    channel_id,
                    message,
                    priority,
                    ..
                } => {
                    let priority = priority.clone().unwrap_or_default().priority;
                    Some(format!("{channel_id}: {message}, {priority}"))
                }
                _ => None,
            })
        })
        .unwrap();
    assert_eq!(sent, ["ada: one, urgent"]);
}

/// Text no account can keep, as its server was just removed, goes back in
/// the composer, and the window says so.
#[gpui_kit::test]
fn text_that_cannot_be_kept_stays_in_the_composer(cx: &mut TestAppContext) {
    let (_main, cx) = in_town(cx);
    let (window, view) = pop_out("http://removed", "ada", cx);
    write(&view, "do not lose me", window.into(), cx);
    window
        .update(&mut cx.cx, |_, window, cx| {
            view.update(cx, |view, cx| view.set_draft_aside(window, cx))
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(written(&view, cx), "do not lose me");
    assert!(settings(cx).drafts_aside.is_empty());
    assert!(toast(&window, "kept-text", cx));
}

fn toast(window: &WindowHandle<PopOutView>, id: &'static str, cx: &VisualTestContext) -> bool {
    window
        .read_with(&cx.cx, |pop_out, cx| pop_out.toasts().read(cx).contains(id))
        .unwrap()
}

/// A mute from a pop-out is done without taking the user out of it; what
/// opens in the main window brings that window forward.
#[gpui_kit::test]
fn only_going_somewhere_leaves_the_pop_out(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let (window, view) = pop_out(HERE, "general", cx);
    let active =
        |cx: &mut VisualTestContext| cx.update(|_, cx| cx.active_window().unwrap().window_id());
    emit(&view, ChannelEvent::SetMuted(true), cx);
    assert_eq!(mutes(&main, cx), ["general"]);
    assert!(muted(&view, cx));
    emit(
        &view,
        ChannelEvent::NotifyOnly("general".into(), "general".into()),
        cx,
    );
    assert!(toast(&window, "notify-only", cx), "said where the user is");
    assert!(!main.read_with(cx, |this, cx| this.toasts.read(cx).contains("notify-only")));
    assert_eq!(active(cx), window.window_id());

    emit(&view, ChannelEvent::ManageMembers, cx);
    let main_id = cx.update(|window, _| window.window_handle().window_id());
    assert_eq!(active(cx), main_id);
}

/// What the main window can't do for a server it doesn't show, the pop-out
/// says, and the shown server is left alone.
#[gpui_kit::test]
fn a_pop_out_of_another_server_says_what_it_cannot_do(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let (window, view) = pop_out(ELSEWHERE, "general", cx);
    emit(&view, ChannelEvent::WantChannels, cx);
    assert!(
        !toast(&window, "pop-out.other-server", cx),
        "nobody asked for it"
    );
    emit(&view, ChannelEvent::SetMuted(true), cx);
    assert!(toast(&window, "pop-out.other-server", cx));
    assert!(mutes(&main, cx).is_empty());
    assert!(!muted(&view, cx));
}

/// The composer offers Schedule by the shown server; on one that can't, the
/// message waits on this computer instead.
#[gpui_kit::test]
fn scheduling_on_a_server_that_cannot_waits_here(cx: &mut TestAppContext) {
    let (_main, cx) = in_town(cx);
    let (window, view) = pop_out(ELSEWHERE, "general", cx);
    window
        .update(&mut cx.cx, |pop_out, _, _| {
            pop_out.without_schedule_for_tests()
        })
        .unwrap();
    emit(
        &view,
        ChannelEvent::Schedule {
            text: "monday".into(),
            files: Vec::new(),
            at: 4_000_000_000_000,
            priority: None,
            weeks: 1,
        },
        cx,
    );
    let held = settings(cx).held_for_online;
    assert_eq!(held.len(), 1);
    assert_eq!(held[0].account, account(ELSEWHERE).data_key());
    assert_eq!(held[0].channel_id, "general");
    assert_eq!(held[0].due_ms, Some(4_000_000_000_000));
}

/// The server refused `action` on a message.
fn refusal(action: &'static str) -> ChangeSet {
    ChangeSet::Failed(CommandError::Server {
        action,
        target: "p1".into(),
        error: "You don't have permission to do that.".into(),
    })
}

/// Every window hears that the server refused something; the user reads it
/// once, in the window where they asked, and not at all for what Matty
/// does by itself.
#[gpui_kit::test]
fn a_refusal_is_said_once_where_the_user_acted(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    // A second pane and a pop-out over the main window's own sync, each with
    // the change stream sync would send it.
    let (to_pane, pane_changes) = async_channel::unbounded();
    let (to_pop_out, pop_out_changes) = async_channel::unbounded();
    let pane = main.update_in(cx, |this, window, cx| {
        let (live, _) = this.live.as_ref().unwrap().fork();
        let pane = cx.new(|cx| {
            PopOutView::new(
                Target::Channel("general".into()),
                HERE.into(),
                Some((live, pane_changes)),
                Host::Split,
                window,
                cx,
            )
        });
        this.split.pane = Some(pane.clone());
        pane
    });
    let (live, _) = main.read_with(cx, |this, _| this.live.as_ref().unwrap().fork());
    let popped = cx.cx.add_window(|window, cx| {
        PopOutView::new(
            Target::Channel("general".into()),
            HERE.into(),
            Some((live, pop_out_changes)),
            Host::Window,
            window,
            cx,
        )
    });
    cx.run_until_parked();
    let in_pop_out = popped
        .update(&mut cx.cx, |pop_out, _, _| {
            pop_out.channel_view().unwrap().clone()
        })
        .unwrap();
    let in_pane = pane.read_with(cx, |pane, _| pane.channel_view().unwrap().clone());
    let in_main = main.read_with(cx, |this, _| this.channel.clone());

    let said = |change: ChangeSet, text: &str, cx: &mut VisualTestContext| {
        to_pane.try_send(change.clone()).unwrap();
        to_pop_out.try_send(change.clone()).unwrap();
        main.update_in(cx, |this, window, cx| this.apply(&change, window, cx));
        cx.run_until_parked();
        let id = SharedString::from(format!("error.{text}"));
        let mut said = Vec::new();
        main.update(cx, |this, cx| {
            this.toasts.update(cx, |toasts, cx| {
                if toasts.contains(&id) {
                    said.push("main");
                    toasts.dismiss(&id, cx);
                }
            })
        });
        pane.update(cx, |pane, cx| {
            pane.toasts().clone().update(cx, |toasts, cx| {
                if toasts.contains(&id) {
                    said.push("second pane");
                    toasts.dismiss(&id, cx);
                }
            })
        });
        popped
            .update(&mut cx.cx, |pop_out, _, cx| {
                pop_out.toasts().clone().update(cx, |toasts, cx| {
                    if toasts.contains(&id) {
                        said.push("pop-out");
                        toasts.dismiss(&id, cx);
                    }
                })
            })
            .unwrap();
        said
    };
    for (view, place) in [
        (&in_pane, "second pane"),
        (&in_main, "main"),
        (&in_pop_out, "pop-out"),
    ] {
        for (action, what) in [
            ("edit", "Couldn't save your edit."),
            ("delete", "Couldn't delete the message."),
            ("pin message", "Couldn't pin the message."),
        ] {
            emit(view, ChannelEvent::Post(PostEvent::Retry("p1".into())), cx);
            let text = format!("{what} You don't have permission to do that.");
            assert_eq!(said(refusal(action), &text, cx), [place], "{action}");
        }
        let nothing: [&str; 0] = [];
        for quiet in ["view", "save draft", "save preferences"] {
            assert_eq!(said(refusal(quiet), "", cx), nothing, "{quiet}");
        }
    }

    // A pop-out that closed leaves the rest to the main window.
    popped
        .update(&mut cx.cx, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    let text = "Couldn't save your edit. You don't have permission to do that.";
    main.update_in(cx, |this, window, cx| {
        this.apply(&refusal("edit"), window, cx);
        assert!(this.toasts.read(cx).contains(&format!("error.{text}")));
    });
}

/// A link opens in the browser wherever it is clicked: split view's second
/// pane, a pop-out, or pasted into the quick switcher.
#[gpui_kit::test]
fn a_link_opens_from_every_window(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let click = |url: &str| ChannelEvent::Post(PostEvent::OpenLink(url.to_owned().into()));

    let second = split(&main, "general", cx);
    emit(&second, click("https://example.com/split"), cx);
    assert_eq!(
        cx.cx.opened_url().as_deref(),
        Some("https://example.com/split")
    );

    let (_window, popped) = pop_out(HERE, "general", cx);
    emit(&popped, click("https://example.com/popped"), cx);
    assert_eq!(
        cx.cx.opened_url().as_deref(),
        Some("https://example.com/popped")
    );

    let switcher = main.read_with(cx, |this, _| this.switcher.clone());
    switcher.update(cx, |_, cx| {
        cx.emit(crate::switcher::SwitcherEvent::OpenLink(
            "https://example.com/pasted".into(),
        ))
    });
    cx.run_until_parked();
    assert_eq!(
        cx.cx.opened_url().as_deref(),
        Some("https://example.com/pasted")
    );
}

/// A link to a file, a network share or another app's address could run
/// something, so it asks before the system opens it.
#[gpui_kit::test]
fn a_link_to_another_app_asks_first(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let (_window, popped) = pop_out(HERE, "general", cx);
    let click = |url: &str| ChannelEvent::Post(PostEvent::OpenLink(url.to_owned().into()));
    for url in [
        "file:///etc/hosts",
        "smb://example.com/share/run.exe",
        "ms-msdt:/id",
        "FILE:///etc/hosts",
    ] {
        emit(&popped, click(url), cx);
        assert_eq!(cx.cx.opened_url(), None, "{url}");
        main.read_with(cx, |this, cx| {
            assert!(this.toasts.read(cx).contains("open-in-app"), "{url}")
        });
    }
    for url in [
        "mailto:ada@example.com",
        "tel:+15550100",
        "HTTPS://example.com",
    ] {
        emit(&popped, click(url), cx);
        assert_eq!(cx.cx.opened_url().as_deref(), Some(url));
    }
}

/// A `mattermost://` link to a page is one Matty opens itself, on whichever
/// server it names, so there is no other app to ask about. Any other link
/// of that scheme still asks.
#[gpui_kit::test]
fn a_link_to_a_page_in_matty_does_not_ask(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let (_window, popped) = pop_out(HERE, "general", cx);
    let click = |url: &str| ChannelEvent::Post(PostEvent::OpenLink(url.to_owned().into()));
    let asks = |this: &MainWindow, cx: &gpui_kit::App| this.toasts.read(cx).contains("open-in-app");

    emit(&popped, click("mattermost://localhost/matty/pl/p9"), cx);
    main.read_with(cx, |this, cx| {
        assert!(!asks(this, cx));
        let asked = this.link_asked.as_ref().map(|(query, _)| query.clone());
        let post_id = "p9".into();
        assert_eq!(asked, Some(matty_sync::LinkQuery::Post { post_id }));
    });
    emit(&popped, click("mattermost://new.example/matty/pl/p9"), cx);
    main.read_with(cx, |this, cx| {
        assert!(!asks(this, cx));
        assert!(this.login.is_some(), "the server is offered");
    });
    emit(&popped, click("mattermost://localhost"), cx);
    main.read_with(cx, |this, cx| assert!(asks(this, cx)));
}

fn draft(channel: &str, text: &'static str, cx: &mut VisualTestContext) -> crate::drafts::Draft {
    use crate::composer_draft::{DraftBook, DraftKey, Kept};
    let kept = Kept {
        text: text.into(),
        ..Kept::default()
    };
    cx.update(|_, cx| DraftBook::put(DraftKey::channel(channel.to_owned()), kept, cx));
    crate::drafts::Draft {
        channel_id: channel.to_owned().into(),
        body: text.into(),
        ..Default::default()
    }
}

/// A draft sent or deleted in Drafts leaves the second pane too, so it
/// can't go twice; only a deleted one can be brought back.
#[gpui_kit::test]
fn a_draft_done_with_leaves_the_second_pane(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let sent = draft("general", "on my way", cx);
    let second = split(&main, "general", cx);
    assert_eq!(written(&second, cx), "on my way");
    main.update_in(cx, |this, window, cx| {
        this.send_draft(&sent, window, cx);
        assert!(!this.toasts.read(cx).contains("undo-drafts"));
    });
    assert_eq!(written(&second, cx), "");

    let deleted = draft("ada", "never mind", cx);
    let second = split(&main, "ada", cx);
    main.update_in(cx, |this, window, cx| {
        this.drop_draft(&deleted, window, cx);
        assert!(this.toasts.read(cx).contains("undo-drafts"));
    });
    assert_eq!(written(&second, cx), "");
}

/// The same for a pop-out. What another device deletes stays in it while
/// it is on screen, as in the main window.
#[gpui_kit::test]
fn a_draft_done_with_leaves_the_pop_out(cx: &mut TestAppContext) {
    use crate::composer_draft::{DraftBook, DraftKey};
    let (main, cx) = in_town(cx);
    let sent = draft("general", "on my way", cx);
    let (window, view) = pop_out(HERE, "general", cx);
    cx.update(|_, cx| crate::popout::opened_for_tests(window, cx));
    assert_eq!(written(&view, cx), "on my way");

    main.update_in(cx, |this, window, cx| this.send_draft(&sent, window, cx));
    assert_eq!(written(&view, cx), "");

    let key = DraftKey::channel("general");
    let deleted = draft("general", "never mind", cx);
    main.update_in(cx, |this, window, cx| {
        this.refresh_composers(&key, window, cx)
    });
    assert_eq!(written(&view, cx), "never mind");
    main.update_in(cx, |this, window, cx| this.drop_draft(&deleted, window, cx));
    assert_eq!(written(&view, cx), "");

    draft("general", "still writing", cx);
    main.update_in(cx, |this, window, cx| {
        this.refresh_composers(&key, window, cx);
        this.draft_arrived(key.clone(), None, window, cx);
        assert!(DraftBook::get(cx, &key).is_some());
    });
    assert_eq!(written(&view, cx), "still writing");
}

/// `channel`'s draft as another device left it, with the file `file_id`.
fn draft_from_elsewhere(
    main: &Entity<MainWindow>,
    (channel_id, message, file_id): (&str, &str, &str),
    cx: &mut VisualTestContext,
) {
    let change = ChangeSet::Draft {
        channel_id: channel_id.into(),
        root_id: String::new(),
        draft: Some(std::sync::Arc::new(matty_api::models::Draft {
            channel_id: channel_id.into(),
            message: message.into(),
            file_ids: vec![file_id.into()],
            ..Default::default()
        })),
        saved_here: false,
    };
    main.update_in(cx, |this, window, cx| this.apply(&change, window, cx));
    cx.run_until_parked();
}

/// Enter in the second pane, and the messages and server files that went.
fn sent_from_second(
    main: &Entity<MainWindow>,
    second: &Entity<ChannelView>,
    cx: &mut VisualTestContext,
) -> Vec<(String, Vec<String>)> {
    let composer = second.read_with(cx, |view, _| view.composer_for_tests().clone());
    cx.update(|window, cx| {
        let input = composer.read(cx).input().clone();
        input.read(cx).focus_handle(cx).focus(window, cx);
    });
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    main.read_with(cx, |this, cx| {
        let pane = this.split.pane.as_ref().unwrap().read(cx);
        pane.sent_for_tests(|command| match command {
            Command::SendPost {
                message, file_ids, ..
            } => Some((message.clone(), file_ids.clone())),
            _ => None,
        })
    })
}

/// The main window takes in what another device did to a draft; the file
/// the second pane uploaded for it still goes with the message.
#[gpui_kit::test]
fn a_file_in_the_second_pane_survives_an_edit_elsewhere(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let (sync, changes) = async_channel::unbounded();
    let second = split_over(&main, "general", changes, cx);
    let upload_id = second.update(cx, |view, cx| {
        view.add_sources([UploadSource::Path("/nowhere/plan.pdf".into())], cx);
        view.tray.uploads()[0].id.to_string()
    });
    cx.run_until_parked();
    let done = ChangeSet::Upload {
        upload_id,
        state: UploadState::Done {
            file_id: "f1".into(),
        },
    };
    sync.try_send(done.clone()).unwrap();
    main.update_in(cx, |this, window, cx| this.apply(&done, window, cx));
    cx.executor()
        .advance_clock(crate::composer_draft::SAVE_PAUSE);
    cx.run_until_parked();

    draft_from_elsewhere(&main, ("general", "The plan", "f1"), cx);
    assert_eq!(written(&second, cx), "The plan");
    let name = second.read_with(cx, |view, _| view.tray.uploads()[0].name.clone());
    assert_eq!(
        sent_from_second(&main, &second, cx),
        [("The plan".to_owned(), vec!["f1".to_owned()])]
    );
    assert_eq!(name.as_ref(), "plan.pdf");
}

/// A split opened on a channel whose draft already has a file sends it.
#[gpui_kit::test]
fn a_split_sends_the_file_its_draft_came_with(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    draft_from_elsewhere(&main, ("general", "The plan", "f1"), cx);
    let second = split(&main, "general", cx);
    assert_eq!(
        sent_from_second(&main, &second, cx),
        [("The plan".to_owned(), vec!["f1".to_owned()])]
    );
}

/// The channel the main pane shows.
fn shown(main: &Entity<MainWindow>, cx: &mut VisualTestContext) -> String {
    main.read_with(cx, |this, cx| this.shown_channel(cx).unwrap().to_string())
}

/// Files and Forward in the second pane leave the main pane where it is.
#[gpui_kit::test]
fn the_second_panes_files_and_forwards_leave_the_main_pane(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let second = split(&main, "general", cx);
    emit(&second, ChannelEvent::OpenFiles, cx);
    assert_eq!(shown(&main, cx), "town");
    main.read_with(cx, |this, cx| {
        assert!(this.right_pane_open);
        assert!(matches!(
            this.right_pane.read(cx).content(),
            Some(crate::right_pane::RightPaneContent::ChannelFiles { channel_name, .. })
                if channel_name == "general"
        ));
    });

    let picked = vec!["general-1".into(), "general-2".into()];
    emit(&second, ChannelEvent::ForwardMany(picked), cx);
    assert_eq!(shown(&main, cx), "town");
    main.read_with(cx, |this, _| assert_eq!(this.forward_more, ["general-2"]));

    // One message forwarded after that goes alone.
    let one = ChannelEvent::Post(PostEvent::Forward("general-3".into()));
    emit(&second, one, cx);
    main.read_with(cx, |this, _| assert!(this.forward_more.is_empty()));
}

/// A message from a direct message only goes back into it, from the second
/// pane and from a pop-out as from the main pane: no picking where.
#[gpui_kit::test]
fn a_direct_message_is_forwarded_back_into_it(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let forward = || ChannelEvent::Post(PostEvent::Forward("ada-1".into()));
    let asks = |cx: &mut VisualTestContext| {
        cx.executor().advance_clock(super::MENU_CLOSED);
        cx.run_until_parked();
        main.update_in(cx, |this, window, cx| {
            let handle = this.forward.read(cx).handle.clone();
            let open = handle.is_open();
            handle.close(window, cx);
            open
        })
    };
    let second = split(&main, "ada", cx);
    emit(&second, forward(), cx);
    assert!(asks(cx), "second pane");
    main.update(cx, |this, _| this.split.pane = None);
    let (_window, popped) = pop_out(HERE, "ada", cx);
    emit(&popped, forward(), cx);
    assert!(asks(cx), "pop-out");
}

/// Muted for good from a pop-out, a channel muted for an hour is no longer
/// on the clock.
#[gpui_kit::test]
fn a_mute_for_good_in_a_pop_out_ends_the_timed_one(cx: &mut TestAppContext) {
    let (_main, cx) = in_town(cx);
    let (window, popped) = pop_out(HERE, "general", cx);
    let until = crate::channel::now_ms() + 3_600_000;
    cx.update(|_, cx| {
        cx.set_global(crate::timed_mute::MuteExpiries(
            [("general".into(), until)].into(),
        ))
    });
    emit(
        &popped,
        ChannelEvent::SetNotifications {
            muted: true,
            notifications: Default::default(),
        },
        cx,
    );
    assert_eq!(
        cx.update(|_, cx| crate::timed_mute::ends("general", cx)),
        None
    );
    let saved = window
        .update(&mut cx.cx, |pop_out, _, _| {
            pop_out.sent_for_tests(|command| match command {
                Command::SetPreferences { preferences } => Some(preferences[0].value.clone()),
                _ => None,
            })
        })
        .unwrap();
    assert_eq!(saved, ["0"]);
}

/// "Added Ada to #general" is not left standing when it did not happen.
#[gpui_kit::test]
fn adding_someone_who_was_refused_is_not_said_done(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let add = |cx: &mut VisualTestContext| {
        let ada = crate::profile::UserProfile {
            user_id: "u-ada".into(),
            display_name: "Ada".into(),
            ..Default::default()
        };
        let switcher = main.read_with(cx, |this, _| this.switcher.clone());
        switcher.update(cx, |_, cx| {
            cx.emit(crate::switcher::SwitcherEvent::Picked {
                pick: crate::switcher::Pick::AddTo(Box::new(ada)),
                channel: "general".into(),
            })
        });
        cx.run_until_parked();
    };
    let says_added = |cx: &mut VisualTestContext| {
        main.read_with(cx, |this, cx| {
            let toasts = this.toasts.read(cx);
            toasts.contains("add-to-channel") || toasts.contains("add-to.u-ada.general")
        })
    };
    add(cx);
    assert!(says_added(cx));
    main.update_in(cx, |this, window, cx| {
        this.apply(&refusal("add members"), window, cx);
    });
    assert!(!says_added(cx));

    main.update(cx, |this, cx| {
        this.set_connection(super::ConnectionState::Offline, cx)
    });
    add(cx);
    assert!(!says_added(cx));
    main.read_with(cx, |this, cx| {
        assert!(this.toasts.read(cx).contains("offline.add members"))
    });
}

/// The terms of service and the test notification can be tried again after
/// the server refused.
#[gpui_kit::test]
fn a_refused_request_can_be_made_again(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    main.update_in(cx, |this, window, cx| {
        let terms = matty_api::models::TermsOfService::default();
        this.set_terms(Some((std::sync::Arc::new(terms), "Acme".into())), cx);
        this.terms.as_mut().unwrap().busy = true;
        this.apply(&refusal("answer the terms of service"), window, cx);
        assert!(!this.terms.as_ref().unwrap().busy);
        assert!(!this.toasts.read(cx).is_empty(), "and says so");

        this.test_notification_sent = true;
        this.apply(&refusal("send a test notification"), window, cx);
        assert!(!this.test_notification_sent);
        this.test_notification_sent = true;
        this.leave_server(window, cx);
        assert!(!this.test_notification_sent);
    });
}

/// Jump from a popped-out list to a reply goes to its thread, which the
/// channel leaves replies to with collapsed threads.
#[gpui_kit::test]
fn a_jump_to_a_reply_from_a_pop_out_opens_its_thread(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let dir = tempfile::tempdir().unwrap();
    let (mut live, _changes) = Live::start(dir.path().join("db"), &account(HERE)).unwrap();
    std::mem::forget(dir);
    live.apply(&change::unreads(&["t1"]));
    for change in sidebar() {
        live.apply(&change);
    }
    live.apply(&ChangeSet::CollapsedThreads(true));
    let (sync, changes) = async_channel::unbounded();
    let window = cx.cx.add_window(|window, cx| {
        let target = Target::Listing(crate::right_pane::PoppedListing::Saved);
        let live = Some((live, changes));
        PopOutView::new(target, HERE.into(), live, Host::Window, window, cx)
    });
    let reply = matty_api::models::Post {
        root_id: "general-1".into(),
        ..crate::live::tests::written("r1", "general", "ada", "On it")
    };
    sync.try_send(ChangeSet::Listing {
        listing: matty_sync::Listing::Saved,
        posts: std::sync::Arc::from(vec![reply]),
    })
    .unwrap();
    cx.run_until_parked();
    let pane = window
        .read_with(&cx.cx, |pop_out, _| pop_out.pane().unwrap().clone())
        .unwrap();
    pane.update(cx, |_, cx| {
        cx.emit(RightPaneEvent::Jump {
            channel: "general".into(),
            post: "r1".into(),
        })
    });
    cx.run_until_parked();
    main.read_with(cx, |this, _| {
        assert_eq!(this.selected_channel.as_deref(), Some("general"));
        assert!(this.right_pane_open);
        let root = this.live.as_ref().unwrap().open_thread_root();
        assert_eq!(root, Some("general-1"));
    });
}

/// #2035: every copy of a private message's link is remembered, from every
/// window, to ask before it goes elsewhere.
#[gpui_kit::test]
fn a_private_link_copied_in_a_pop_out_is_known(cx: &mut TestAppContext) {
    let (_main, cx) = in_town(cx);
    let (_window, popped) = pop_out(HERE, "ada", cx);
    let copy = |post: &str| PostEvent::CopyTitledLink {
        post: post.to_owned().into(),
        text: "Plan".into(),
    };
    emit(&popped, ChannelEvent::Post(copy("p1")), cx);
    let link = PostEvent::CopyLink("p2".into());
    emit(&popped, ChannelEvent::Post(link), cx);
    let known = cx.update(|_, cx| {
        let links = cx.try_global::<crate::channel::PrivateLinks>().cloned();
        let mut posts: Vec<_> = links.unwrap_or_default().0.into_keys().collect();
        posts.sort();
        posts
    });
    assert_eq!(known, ["p1", "p2"]);
}

/// #2446: with App link picked, every copy that holds a link to a message
/// or channel holds the `mattermost://` one, in every window.
#[gpui_kit::test]
fn copied_links_take_the_form_the_user_picked(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let (_window, popped) = pop_out(HERE, "ada", cx);
    let copied = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
            .unwrap()
    };
    let channel = main.read_with(cx, |this, _| this.channel.clone());
    let copies = |cx: &mut VisualTestContext| {
        let mut all = Vec::new();
        for view in [&channel, &popped] {
            emit(
                view,
                ChannelEvent::Post(PostEvent::CopyLink("p1".into())),
                cx,
            );
            all.push(copied(cx));
            let titled = PostEvent::CopyTitledLink {
                post: "p1".into(),
                text: "Plan".into(),
            };
            emit(view, ChannelEvent::Post(titled), cx);
            all.push(copied(cx));
        }
        main.update_in(cx, |this, _, cx| this.copy_channel_link("town", cx));
        all.push(copied(cx));
        all
    };
    let web = copies(cx);
    assert!(web.iter().all(|text| text.contains("http://")), "{web:?}");
    cx.update(|_, cx| {
        crate::settings::change(cx, |s| {
            s.copied_links = crate::settings::CopiedLinks::App;
        })
    });
    let app: Vec<String> = web
        .iter()
        .map(|text| text.replace("http://", "mattermost://"))
        .collect();
    assert_eq!(copies(cx), app);
}

/// Others see the user typing in a thread, as in the channel.
#[gpui_kit::test]
fn typing_a_reply_tells_the_thread(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let written = |id: &str, root: &str| matty_api::models::Post {
        root_id: root.into(),
        ..crate::live::tests::written(id, "town", "ada", "hello")
    };
    main.update_in(cx, |this, window, cx| {
        this.open_thread("town-1".into(), cx);
        let thread = [written("town-1", ""), written("r1", "town-1")];
        this.apply(&change::thread("town-1", thread), window, cx);
        let composer = this.right_pane.read(cx).composer.clone();
        composer.update(cx, |composer, cx| composer.focus(window, cx));
    });
    crate::surface::draw(cx);
    cx.simulate_input("On it");
    main.read_with(cx, |this, _| {
        let sent = this.live.as_ref().unwrap().sent.borrow();
        assert!(sent.iter().any(|command| matches!(
            command,
            Command::Typing { channel_id, parent_id }
                if channel_id == "town" && parent_id == "town-1"
        )));
    });
}

/// #1853: typing a mention in a thread asks once for the names in its
/// channel, open or not, and a slip in one then asks before it goes.
#[gpui_kit::test]
fn a_mistyped_mention_in_a_thread_of_another_channel_asks_first(cx: &mut TestAppContext) {
    let (main, cx) = in_town(cx);
    let written = |id: &str, root: &str| matty_api::models::Post {
        root_id: root.into(),
        ..crate::live::tests::written(id, "general", "ada", "hello")
    };
    main.update_in(cx, |this, window, cx| {
        this.open_thread("general-1".into(), cx);
        let thread = [written("general-1", ""), written("r1", "general-1")];
        this.apply(&change::thread("general-1", thread), window, cx);
        this.apply(&change::stats("general", 2, 0), window, cx);
        let composer = this.right_pane.read(cx).composer.clone();
        composer.update(cx, |composer, cx| composer.focus(window, cx));
    });
    crate::surface::draw(cx);
    cx.simulate_input("@grace.hoper hi @gra");
    main.update_in(cx, |this, window, cx| {
        let asked = {
            let sent = this.live.as_ref().unwrap().sent.borrow();
            let members = |command: &&Command| {
                matches!(command, Command::Request(Request::ChannelMembers { channel_id })
                    if channel_id == "general")
            };
            sent.iter().filter(members).count()
        };
        assert_eq!(asked, 1);
        let members = ChangeSet::ChannelMembers {
            channel_id: "general".into(),
            users: vec![crate::live::tests::user("grace", "grace.hopper")].into(),
            admins: Vec::new().into(),
        };
        this.apply(&members, window, cx);
        this.right_pane.update(cx, |pane, cx| {
            pane.send_past_private_link("hi @grace.hoper".into(), window, cx);
            assert!(pane.any_dialog_open(cx), "it asks first");
        });
    });
}

/// A click on a file a pop-out saved already opens it, as in the main
/// window.
#[gpui_kit::test]
fn a_saved_file_opens_from_a_pop_out(cx: &mut TestAppContext) {
    use crate::attachments::{Downloads, FileDownload};
    let (_main, cx) = in_town(cx);
    let (_window, popped) = pop_out(HERE, "general", cx);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("roadmap.pdf");
    std::fs::write(&path, "x").unwrap();
    let saved = FileDownload::Saved(path.clone());
    cx.update(|_, cx| Downloads::set(cx, "f1".into(), saved));
    let click = PostEvent::OpenFile("f1".into());
    emit(&popped, ChannelEvent::Post(click), cx);
    assert_eq!(cx.cx.opened_path(), Some(path));
}
