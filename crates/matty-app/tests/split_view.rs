//! Split view (#222) over the preview's fixtures: a saved split opens again
//! beside the main channel without counting as read, focus moves between
//! the panes and marks the focused one's channel read, the second pane's
//! composer sends into its own channel, sidebar clicks open in the focused
//! pane, the panes swap, and closing the focused pane ends the split and
//! forgets it. What the second pane asks for lands in it: a notification
//! about its channel focuses it, a direct message it opens opens there,
//! leaving or archiving its channel closes it, and its toasts join the
//! main window's.
#![allow(clippy::unwrap_used)]

use gpui_kit::{AnyView, IntoElement, Modifiers, MouseButton, Render, VisualTestContext};
use matty_app::settings::{SettingsStore, SplitPlace};

struct Root(AnyView);

impl Render for Root {
    fn render(
        &mut self,
        _: &mut gpui_kit::Window,
        _: &mut gpui_kit::Context<Self>,
    ) -> impl IntoElement {
        self.0.clone()
    }
}

/// The labels of everything drawn now.
fn labels(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .filter_map(|element| element.label().map(|label| label.to_string()))
            .collect()
    })
}

fn has(cx: &mut VisualTestContext, label: &str) -> bool {
    labels(cx).iter().any(|drawn| drawn == label)
}

fn click(cx: &mut VisualTestContext, label: &str) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let center = cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .find(|element| element.label().is_some_and(|l| l == label))
            .unwrap_or_else(|| panic!("nothing is labelled {label:?}"))
            .bounds()
            .center()
    });
    cx.simulate_mouse_down(center, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(center, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
}

fn close_pane_keys() -> &'static str {
    if cfg!(target_os = "macos") {
        "cmd-alt-w"
    } else {
        "ctrl-alt-w"
    }
}

#[gpui_kit::test]
fn two_channels_side_by_side_follow_focus(cx: &mut gpui_kit::TestAppContext) {
    // Its own test binary, so turning the fixtures on touches nothing else.
    matty_app::preview::set("1".into());
    cx.update(matty_app::test_support::init);
    // The preview's split, saved as a server's is, with an unread channel.
    cx.update(|cx| {
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| {
                settings.splits = vec![SplitPlace {
                    server: String::new(),
                    channel_id: "town-square".into(),
                    ratio: 0.5,
                }]
            })
        })
    });
    let mut main = None;
    let window = cx.add_window(|window, cx| {
        let view = matty_app::test_support::main_window(window, cx);
        main = Some(view.clone());
        Root(view)
    });
    let main = main.unwrap();
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    let unread = |cx: &mut VisualTestContext, id: &str| {
        let main = main.clone();
        cx.update(|_, cx| matty_app::test_support::is_unread(&main, id, cx))
    };
    let split = |cx: &mut VisualTestContext| {
        let main = main.clone();
        cx.update(|_, cx| matty_app::test_support::split(&main, cx))
    };

    // The saved split is back, beside the main channel, which keeps focus:
    // the second channel shows but is not read.
    assert!(has(&mut cx, "Left pane, general, focused"));
    assert!(has(&mut cx, "Right pane, town-square"));
    assert!(
        unread(&mut cx, "town-square"),
        "an unfocused pane reads nothing"
    );

    // F6 moves focus to the second pane, which now counts as seen.
    cx.simulate_keystrokes("f6");
    cx.run_until_parked();
    assert!(has(&mut cx, "Right pane, town-square, focused"));
    assert!(has(&mut cx, "Left pane, general"));
    assert!(!unread(&mut cx, "town-square"), "the focused pane reads it");

    // Folding shows only the focused conversation. The pointer can still
    // reach either channel and the split comes back with its focus intact.
    let wide = cx.update(|window, _| window.viewport_size());
    cx.simulate_resize(gpui_kit::size(gpui_kit::px(390.), gpui_kit::px(720.)));
    cx.run_until_parked();
    assert!(!has(&mut cx, "Resize split view"));
    click(&mut cx, "Focus other pane");
    assert!(!cx.update(|_, cx| matty_app::test_support::second_pane_focused(&main, cx)));
    cx.simulate_keystrokes("f6");
    cx.run_until_parked();
    cx.simulate_resize(wide);
    cx.run_until_parked();
    assert!(has(&mut cx, "Right pane, town-square, focused"));

    // Its composer has focus and sends into its own channel.
    cx.simulate_input("hello from the split");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let (channel, bodies) = split(&mut cx).unwrap();
    assert_eq!(channel, "town-square");
    assert_eq!(
        bodies.last().map(String::as_str),
        Some("hello from the split")
    );

    // A sidebar click opens in the focused pane, and reads it there.
    assert!(unread(&mut cx, "help-desk"));
    click(&mut cx, "help-desk");
    assert_eq!(split(&mut cx).unwrap().0, "help-desk");
    assert!(has(&mut cx, "Left pane, general"));
    assert!(!unread(&mut cx, "help-desk"));
    assert!(unread(&mut cx, "lena"), "other channels stay unread");

    // The left header's Swap panes trades the channels; the click put
    // focus on the left, where it stays.
    click(&mut cx, "Channel actions");
    cx.update(|window, cx| {
        window.draw(cx).clear(cx);
        assert!(gpuicn::audit::unnamed_controls(window).is_empty());
    });
    click(&mut cx, "Swap panes");
    assert_eq!(split(&mut cx).unwrap().0, "general");
    assert!(has(&mut cx, "Left pane, help-desk, focused"));
    assert!(has(&mut cx, "Right pane, general"));

    // Back on the right, closing the focused pane ends the split and
    // forgets it.
    cx.simulate_keystrokes("f6");
    cx.run_until_parked();
    assert!(has(&mut cx, "Right pane, general, focused"));
    cx.simulate_keystrokes(close_pane_keys());
    cx.run_until_parked();
    assert!(split(&mut cx).is_none());
    assert!(!labels(&mut cx).iter().any(|l| l.starts_with("Right pane")));
    let saved = cx.update(|_, cx| SettingsStore::global(cx).read(cx).get().splits.len());
    assert_eq!(saved, 0);
}

/// The preview's main window, with `second` saved as its split.
fn split_window(cx: &mut gpui_kit::TestAppContext, second: &str) -> (VisualTestContext, AnyView) {
    matty_app::preview::set("1".into());
    cx.update(matty_app::test_support::init);
    let second = second.to_owned();
    cx.update(|cx| {
        SettingsStore::global(cx).update(cx, |store, cx| {
            store.update(cx, |settings| {
                settings.splits = vec![SplitPlace {
                    server: String::new(),
                    channel_id: second,
                    ratio: 0.5,
                }]
            })
        })
    });
    let mut main = None;
    let window = cx.add_window(|window, cx| {
        let view = matty_app::test_support::main_window(window, cx);
        main = Some(view.clone());
        Root(view)
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    cx.update(|window, _| window.activate_window());
    cx.run_until_parked();
    (cx, main.unwrap())
}

fn second(cx: &mut VisualTestContext, main: &AnyView) -> Option<String> {
    cx.update(|_, cx| matty_app::test_support::split(main, cx))
        .map(|(channel, _)| channel)
}

fn first(cx: &mut VisualTestContext, main: &AnyView) -> Option<String> {
    cx.update(|_, cx| matty_app::test_support::main_channel(main, cx))
}

#[gpui_kit::test]
fn a_notification_about_the_second_channel_focuses_its_pane(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, main) = split_window(cx, "town-square");
    assert!(has(&mut cx, "Left pane, general, focused"));
    let post = matty_app::preview::channel("town-square")
        .and_then(|channel| channel.posts.first().map(|post| post.id.to_string()))
        .unwrap();

    cx.update(|window, cx| {
        matty_app::test_support::click_notification(&main, "town-square", &post, window, cx)
    });
    cx.run_until_parked();
    assert_eq!(first(&mut cx, &main).as_deref(), Some("general"));
    assert_eq!(second(&mut cx, &main).as_deref(), Some("town-square"));
    assert!(cx.update(|_, cx| matty_app::test_support::second_pane_focused(&main, cx)));
    assert!(has(&mut cx, "Right pane, town-square, focused"));

    // A notification about another channel still opens in the main pane.
    cx.update(|window, cx| {
        matty_app::test_support::click_notification(&main, "design", "", window, cx)
    });
    cx.run_until_parked();
    assert_eq!(first(&mut cx, &main).as_deref(), Some("design"));
    assert_eq!(second(&mut cx, &main).as_deref(), Some("town-square"));
}

#[gpui_kit::test]
fn a_direct_message_asked_for_in_the_second_pane_opens_there(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, main) = split_window(cx, "town-square");
    cx.update(|_, cx| {
        matty_app::test_support::split_ask(
            &main,
            matty_app::popout::Ask::OpenDirect("u-lena".into()),
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(second(&mut cx, &main).as_deref(), Some("lena"));
    assert_eq!(first(&mut cx, &main).as_deref(), Some("general"));
    assert!(has(&mut cx, "Right pane, Lena Fischer, focused"));

    // So does a channel from the quick switcher.
    let keys = if cfg!(target_os = "macos") {
        "cmd-k"
    } else {
        "ctrl-k"
    };
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
    // The field takes focus on the frame after the dialog mounts, which a
    // test window never asks for; a click puts it there.
    click(&mut cx, "Search commands");
    cx.simulate_input("help-desk");
    cx.run_until_parked();
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(second(&mut cx, &main).as_deref(), Some("help-desk"));
    assert_eq!(first(&mut cx, &main).as_deref(), Some("general"));
}

#[gpui_kit::test]
fn leaving_or_archiving_the_second_channel_closes_its_pane(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, main) = split_window(cx, "town-square");
    let saved = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| SettingsStore::global(cx).read(cx).get().splits.len())
    };
    cx.simulate_keystrokes("f6");
    cx.run_until_parked();

    // Leaving it closes the pane and forgets the split; the main pane
    // stays where it was.
    cx.update(|_, cx| {
        matty_app::test_support::split_ask(
            &main,
            matty_app::popout::Ask::Leave("town-square".into()),
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(second(&mut cx, &main), None);
    assert_eq!(saved(&mut cx), 0);
    assert_eq!(first(&mut cx, &main).as_deref(), Some("general"));
    assert!(!labels(&mut cx).iter().any(|l| l.starts_with("Right pane")));
    assert!(
        !has(&mut cx, "town-square"),
        "the row goes from the sidebar"
    );

    // Archiving it does too.
    click(&mut cx, "help-desk");
    let keys = if cfg!(target_os = "macos") {
        "cmd-\\"
    } else {
        "ctrl-\\"
    };
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
    assert_eq!(second(&mut cx, &main).as_deref(), Some("general"));
    cx.update(|_, cx| {
        matty_app::test_support::split_ask(
            &main,
            matty_app::popout::Ask::Archive("general".into()),
            cx,
        )
    });
    cx.run_until_parked();
    assert_eq!(second(&mut cx, &main), None);
    assert_eq!(saved(&mut cx), 0);
    assert_eq!(first(&mut cx, &main).as_deref(), Some("help-desk"));
}

#[gpui_kit::test]
fn the_second_pane_toasts_in_the_main_window(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, main) = split_window(cx, "town-square");
    let shown = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| matty_app::test_support::toasts_shown(&main, cx))
    };
    assert!(!shown(&mut cx));
    // The preview has no server, so the link cannot be copied: a toast.
    let post = matty_app::preview::channel("town-square")
        .and_then(|channel| channel.posts.first().map(|post| post.id.to_string()))
        .unwrap();
    cx.update(|_, cx| matty_app::test_support::split_copy_link(&main, &post, cx));
    cx.run_until_parked();
    assert!(shown(&mut cx), "one toast stack, the main window's");
}

/// Typing with focus resting on the second pane (after a click on it, not
/// in its composer) goes to that pane's composer, not the main one (#906).
#[gpui_kit::test]
fn typing_on_the_second_pane_goes_to_its_composer(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestQueryExt as _;
    let (mut cx, _main) = split_window(cx, "town-square");
    let pane = labels(&mut cx)
        .into_iter()
        .find(|label| label.starts_with("Right pane, town-square"))
        .expect("the second pane is drawn");
    // An empty stretch of the pane, just under its top edge.
    let at = cx.update(|window, _| {
        let bounds = window
            .elements()
            .into_iter()
            .find(|element| element.label().is_some_and(|l| l == pane))
            .unwrap()
            .bounds();
        gpui_kit::point(bounds.center().x, bounds.origin.y + gpui_kit::px(4.))
    });
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
    cx.run_until_parked();
    assert!(has(&mut cx, "Right pane, town-square, focused"));
    let typing = cx.update(|window, _| {
        window
            .context_stack()
            .iter()
            .any(|context| context.contains("Input"))
    });
    assert!(!typing, "the click left focus resting on the pane");

    cx.simulate_input("hi");
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let composers: Vec<(f32, String)> = cx.update(|window, _| {
        window
            .elements()
            .into_iter()
            .filter(|element| element.label().is_some_and(|l| l == "Message"))
            .map(|element| {
                let x: f32 = element.bounds().origin.x.into();
                (
                    x,
                    element.value().map(|v| v.to_string()).unwrap_or_default(),
                )
            })
            .collect()
    });
    let (left, right) = (
        composers.iter().min_by(|a, b| a.0.total_cmp(&b.0)).unwrap(),
        composers.iter().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap(),
    );
    assert_eq!(composers.len(), 2, "{composers:?}");
    assert_eq!(right.1, "hi", "the second pane's composer");
    assert_eq!(left.1, "", "not the main one");
}

/// Lets timers run out, then draws.
fn settle(cx: &mut VisualTestContext) {
    for _ in 0..3 {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(400));
    }
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
}

/// A draft is marked in the sidebar only while its pane is out of sight:
/// both panes count while side by side, and once the split folds, only
/// the focused one does. Unfolding hides the marks again.
#[gpui_kit::test]
fn a_draft_in_a_folded_away_pane_is_marked(cx: &mut gpui_kit::TestAppContext) {
    let (mut cx, main) = split_window(cx, "town-square");
    let marked = |cx: &mut VisualTestContext, id: &str| {
        let (drafted, _) = cx.update(|_, cx| matty_app::test_support::sidebar_drafts(&main, cx));
        drafted.iter().any(|drafted| drafted == id)
    };
    let count = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| matty_app::test_support::sidebar_drafts(&main, cx).1)
    };
    let before = count(&mut cx);

    // A draft in each pane, side by side: neither is marked.
    cx.simulate_keystrokes(if cfg!(target_os = "macos") {
        "cmd-shift-l"
    } else {
        "ctrl-shift-l"
    });
    cx.simulate_input("left draft");
    cx.simulate_keystrokes("f6");
    settle(&mut cx);
    assert!(has(&mut cx, "Right pane, town-square, focused"));
    cx.simulate_input("right draft");
    settle(&mut cx);
    assert!(!marked(&mut cx, "general") && !marked(&mut cx, "town-square"));
    assert_eq!(count(&mut cx), before);

    // Folded with the second pane focused, the first one's draft is out of
    // sight.
    let wide = cx.update(|window, _| window.viewport_size());
    let narrow = gpui_kit::size(gpui_kit::px(390.), gpui_kit::px(720.));
    cx.simulate_resize(narrow);
    settle(&mut cx);
    assert!(marked(&mut cx, "general"), "the hidden first pane's draft");
    assert!(!marked(&mut cx, "town-square"));
    assert_eq!(count(&mut cx), before + 1);

    // Unfolded, both show again.
    cx.simulate_resize(wide);
    settle(&mut cx);
    assert!(!marked(&mut cx, "general") && !marked(&mut cx, "town-square"));
    assert_eq!(count(&mut cx), before);

    // Folded with the first pane focused, the second one's is.
    cx.simulate_keystrokes("f6");
    settle(&mut cx);
    assert!(has(&mut cx, "Left pane, general, focused"));
    cx.simulate_resize(narrow);
    settle(&mut cx);
    assert!(
        marked(&mut cx, "town-square"),
        "the hidden second pane's draft"
    );
    assert!(!marked(&mut cx, "general"));
    assert_eq!(count(&mut cx), before + 1);

    cx.simulate_resize(wide);
    settle(&mut cx);
    assert!(!marked(&mut cx, "general") && !marked(&mut cx, "town-square"));
    assert_eq!(count(&mut cx), before);
}

/// A text selection stays in the pane it starts in: a drag from the main
/// channel that ends on the second pane's text selects nothing of it.
#[gpui_kit::test]
fn a_selection_stays_in_the_pane_it_starts_in(cx: &mut gpui_kit::TestAppContext) {
    use gpui_kit::test::TestQueryExt as _;
    let (mut cx, _main) = split_window(cx, "town-square");
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let (left, right) = cx.update(|window, _| {
        let mut composers: Vec<_> = window
            .elements()
            .into_iter()
            .filter(|element| element.label().is_some_and(|l| l == "Message"))
            .map(|element| element.bounds())
            .collect();
        composers.sort_by(|a, b| f32::from(a.origin.x).total_cmp(&f32::from(b.origin.x)));
        (composers[0], composers[composers.len() - 1])
    });
    assert!(left.right() < right.left(), "two panes side by side");
    let px = gpui_kit::px;
    // A pane's author names, top to bottom: each message's text runs on the
    // lines under its name, wherever the transcript puts the rows.
    let names_in = |pane: gpui_kit::Bounds<gpui_kit::Pixels>, cx: &mut VisualTestContext| {
        let mut names: Vec<_> = cx.update(|window, _| {
            window
                .elements()
                .into_iter()
                .filter(|element| {
                    let bounds = element.bounds();
                    element
                        .label()
                        .is_some_and(|label| !label.is_empty() && !label.contains(','))
                        && bounds.left() > pane.left()
                        && bounds.right() < pane.right()
                        && bounds.size.height > px(8.)
                        && bounds.size.height < px(18.)
                })
                .map(|element| element.bounds())
                .collect()
        });
        names.sort_by(|a, b| f32::from(a.origin.y).total_cmp(&f32::from(b.origin.y)));
        assert!(names.len() > 1, "several messages: {names:?}");
        (names[0], names[names.len() - 1])
    };
    // A line of a message's text, under its author's name.
    let text_under = |name: gpui_kit::Bounds<gpui_kit::Pixels>, x: f32| {
        gpui_kit::point(name.left() + px(x), name.bottom() + px(10.))
    };
    let drag = |from, to, cx: &mut VisualTestContext| {
        cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        let over = gpui_kit::point(from.x + px(36.), from.y);
        cx.simulate_mouse_move(over, Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(gpui_kit::base::TextSelection::selected_text)
    };
    let (first, last) = names_in(left, &mut cx);
    let (right_first, right_last) = names_in(right, &mut cx);
    // What the second pane's own text is, selected from inside it.
    let theirs = drag(
        text_under(right_first, 4.),
        text_under(right_last, 200.),
        &mut cx,
    );
    assert!(
        !theirs.trim().is_empty(),
        "the second pane's drag selected text"
    );
    let inside = drag(text_under(first, 4.), text_under(last, 200.), &mut cx);
    assert!(!inside.trim().is_empty(), "the drag selected text");
    // From the main pane to the second pane's last message.
    let across = drag(text_under(first, 4.), text_under(right_last, 200.), &mut cx);
    for line in theirs.lines().map(str::trim).filter(|line| line.len() > 8) {
        assert!(
            !across.contains(line),
            "the drag reached into the second pane: {line:?} in {across:?}"
        );
    }
}
