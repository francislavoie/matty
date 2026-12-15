//! The window's own chrome, as Linux draws it under client-side decorations:
//! its edges resize it, its headers drag it once the pointer moves past a
//! threshold (a button keeps a click that wobbles less, a resize handle its
//! own drag), the
//! window controls keep a row of their own above the right pane, tooltips go
//! when the pointer leaves the window, and the mouse's back and forward
//! buttons step through history.
//!
//! GPUI's test window panics on `start_window_move` and `zoom`, so a press
//! that would drag or zoom the window by mistake fails these tests.
#![allow(clippy::unwrap_used)]

use gpui_kit::{
    AnyView, Bounds, Decorations, IntoElement, Modifiers, MouseButton, NavigationDirection, Pixels,
    Point, Render, Tiling, VisualTestContext, point, px, size,
};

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

fn preview(cx: &mut gpui_kit::TestAppContext) -> VisualTestContext {
    // Preview mode is set once per process, so every test needs the long group name.
    matty_app::preview::set("long-names".into());
    cx.update(matty_app::test_support::init);
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    let cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    cx
}

/// Decorates the window as a Linux desktop without server-side decorations
/// does, GNOME's for one.
fn client_decorated(cx: &mut VisualTestContext) {
    let window = cx.update(|window, _| window.window_handle());
    cx.simulate_window_decorations_change(
        window,
        Decorations::Client {
            tiling: Tiling::default(),
        },
    );
    cx.run_until_parked();
}

/// Every element labelled `label`, top first.
fn all(cx: &mut VisualTestContext, label: &str) -> Vec<Bounds<Pixels>> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let mut found: Vec<_> = cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .filter(|element| element.label().is_some_and(|l| l == label))
            .map(|element| element.bounds())
            .collect()
    });
    found.sort_by(|a, b| a.top().partial_cmp(&b.top()).unwrap());
    found
}

/// The first element whose label starts with `prefix`.
fn starting(cx: &mut VisualTestContext, prefix: &str) -> Bounds<Pixels> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .find(|element| element.label().is_some_and(|l| l.starts_with(prefix)))
            .map(|element| element.bounds())
            .unwrap_or_else(|| panic!("nothing is labelled {prefix}…"))
    })
}

fn find(cx: &mut VisualTestContext, label: &str) -> Bounds<Pixels> {
    all(cx, label)
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("nothing is labelled {label:?}"))
}

fn shown(cx: &mut VisualTestContext, label: &str) -> bool {
    !all(cx, label).is_empty()
}

fn press(cx: &mut VisualTestContext, at: Point<Pixels>, count: usize) {
    cx.simulate_event(gpui_kit::MouseDownEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::none(),
        click_count: count,
        first_mouse: false,
    });
}

fn release(cx: &mut VisualTestContext, at: Point<Pixels>, count: usize) {
    cx.simulate_event(gpui_kit::MouseUpEvent {
        button: MouseButton::Left,
        position: at,
        modifiers: Modifiers::none(),
        click_count: count,
    });
    cx.run_until_parked();
}

fn drag_to(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::none());
}

fn click(cx: &mut VisualTestContext, label: &str) {
    let at = find(cx, label).center();
    press(cx, at, 1);
    release(cx, at, 1);
}

/// The rows the sidebar marks as the current destination.
fn current(cx: &mut VisualTestContext) -> Vec<String> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .filter_map(|element| {
                element
                    .label()?
                    .strip_suffix(", current destination")
                    .map(str::to_owned)
            })
            .collect()
    })
}

#[gpui_kit::test]
fn the_frame_keeps_its_edges_for_resizing(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    client_decorated(&mut cx);
    let paddings = cx.update(|window, _| gpui_kit::component::window_paddings(window));

    // The content starts inside the frame's 1px border, so the band along
    // each edge is the frame's.
    assert_eq!(find(&mut cx, "Resize sidebar").top(), paddings.top + px(1.));

    // A press on the frame's top edge resizes the window: dragging from it
    // never reaches the header under it as a window move.
    let edge = point(px(400.), paddings.top + px(0.5));
    press(&mut cx, edge, 1);
    drag_to(&mut cx, point(px(400.), paddings.top + px(20.)));
    release(&mut cx, point(px(400.), paddings.top + px(20.)), 1);
}

#[gpui_kit::test]
fn a_header_button_keeps_its_click_when_the_pointer_wobbles(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    let star = find(&mut cx, "Add to favorites").center();
    press(&mut cx, star, 1);
    drag_to(&mut cx, star + point(px(1.), px(0.)));
    drag_to(&mut cx, star + point(px(3.), px(1.)));
    release(&mut cx, star + point(px(3.), px(1.)), 1);
    assert!(
        shown(&mut cx, "Remove from favorites"),
        "the press stays a click on the star"
    );
}

// On Windows the header's controls stay out of its native caption hitbox
// (`chrome::exclude_from_drag`), so their presses never reach the drag area.
#[gpui_kit::test]
#[cfg_attr(
    windows,
    ignore = "header controls are out of the drag area on Windows"
)]
#[should_panic(expected = "not implemented")]
fn dragging_a_header_button_past_the_threshold_moves_the_window(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    let star = find(&mut cx, "Add to favorites").center();
    press(&mut cx, star, 1);
    drag_to(&mut cx, star + point(px(2.), px(1.)));
    assert!(shown(&mut cx, "Add to favorites"), "no click yet");
    drag_to(&mut cx, star + point(px(12.), px(0.)));
}

#[gpui_kit::test]
fn dragging_the_sidebar_resize_handle_in_the_header_row_never_moves_the_window(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut cx = preview(cx);
    let handle = find(&mut cx, "Resize sidebar");
    let row = find(&mut cx, "Add to favorites").center().y;
    let from = point(handle.center().x, row);
    assert!(handle.top() <= row && row <= handle.bottom());
    press(&mut cx, from, 1);
    drag_to(&mut cx, from + point(px(2.), px(0.)));
    drag_to(&mut cx, from + point(px(40.), px(0.)));
    release(&mut cx, from + point(px(40.), px(0.)), 1);
}

#[gpui_kit::test]
fn a_double_click_on_a_header_button_does_not_zoom(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    let star = find(&mut cx, "Add to favorites").center();
    for count in 1..=2 {
        press(&mut cx, star, count);
        release(&mut cx, star, count);
    }
    assert!(
        shown(&mut cx, "Add to favorites"),
        "both clicks went to the star"
    );
}

/// Opens Recent mentions beside the channel, docked at the window's right.
fn mentions_docked(cx: &mut VisualTestContext) {
    cx.simulate_resize(size(px(1400.), px(800.)));
    client_decorated(cx);
    click(cx, "Recent mentions");
}

#[gpui_kit::test]
fn the_window_controls_keep_a_row_above_the_right_pane(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    mentions_docked(&mut cx);
    let right = frame_right(&mut cx);
    let mentions = find(&mut cx, "Recent mentions");
    let close = find(&mut cx, "Close");
    if cfg!(target_os = "macos") {
        // Native traffic lights are on the left. Close shares this row.
        assert_eq!(close.center().y, mentions.center().y);
        assert!(close.right() <= mentions.left());
        return;
    }
    assert!(
        close.top() >= mentions.bottom(),
        "the pane's header is under the controls: {close:?} {mentions:?}"
    );
    assert!(
        right - close.right() < px(16.),
        "the pane's Close ends its header: {close:?} {right:?}"
    );
}

/// Where the window's content ends on the right, inside the frame.
fn frame_right(cx: &mut VisualTestContext) -> Pixels {
    cx.update(|window, _| {
        window.viewport_size().width - gpui_kit::component::window_paddings(window).right - px(1.)
    })
}

#[gpui_kit::test]
#[should_panic(expected = "not implemented")]
fn dragging_the_empty_row_above_the_right_pane_moves_the_window(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    mentions_docked(&mut cx);
    // The row's empty start, left of Mentions and the window controls.
    let mentions = find(&mut cx, "Recent mentions");
    let empty = point(frame_right(&mut cx) - px(360.), mentions.center().y);
    assert!(empty.x < mentions.left());
    press(&mut cx, empty, 1);
    drag_to(&mut cx, empty + point(px(1.), px(1.)));
    drag_to(&mut cx, empty + point(px(10.), px(0.)));
}

#[gpui_kit::test]
fn a_tooltip_goes_when_the_pointer_leaves_the_window(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    let star = find(&mut cx, "Add to favorites").center();
    cx.simulate_mouse_move(star, None, Modifiers::none());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(cx.debug_bounds("anchored-tooltip").is_some());

    cx.simulate_event(gpui_kit::MouseExitEvent {
        position: star,
        pressed_button: None,
        modifiers: Modifiers::none(),
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(cx.debug_bounds("anchored-tooltip").is_none());
}

#[gpui_kit::test]
fn the_mouse_back_and_forward_buttons_step_through_history(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    assert_eq!(current(&mut cx), vec!["general".to_owned()]);
    click(&mut cx, "random");
    assert_eq!(current(&mut cx), vec!["random".to_owned()]);

    let content = cx.update(|window, _| {
        let viewport = window.viewport_size();
        point(viewport.width * 0.6, viewport.height * 0.5)
    });
    let navigate = |cx: &mut VisualTestContext, direction| {
        let button = MouseButton::Navigate(direction);
        cx.simulate_mouse_down(content, button, Modifiers::none());
        cx.simulate_mouse_up(content, button, Modifiers::none());
        cx.run_until_parked();
    };
    navigate(&mut cx, NavigationDirection::Back);
    assert_eq!(current(&mut cx), vec!["general".to_owned()]);
    navigate(&mut cx, NavigationDirection::Forward);
    assert_eq!(current(&mut cx), vec!["random".to_owned()]);
}

#[gpui_kit::test]
fn a_long_channel_name_truncates_before_the_header_buttons(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    cx.simulate_resize(size(px(900.), px(700.)));
    let group = starting(&mut cx, "Priya Nair, Sam Okafor, Lena Fischer").center();
    press(&mut cx, group, 1);
    release(&mut cx, group, 1);
    let viewport = cx.update(|window, _| window.viewport_size());
    let title = find(&mut cx, "Channel menu");
    let star = find(&mut cx, "Add to favorites");
    let actions = find(&mut cx, "Channel actions");
    assert!(title.right() <= star.left(), "{title:?} {star:?}");
    assert!(star.right() <= actions.left(), "{star:?} {actions:?}");
    assert!(actions.right() <= viewport.width, "{actions:?}");
}

/// Whether the control labelled `label` shows pressed.
fn pressed(cx: &mut VisualTestContext, label: &str) -> Option<bool> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .find(|element| element.label().is_some_and(|l| l == label))
            .and_then(|element| element.checked())
    })
}

/// The first label that ends with `suffix`.
fn label_ending(cx: &mut VisualTestContext, suffix: &str) -> Option<String> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window
            .elements()
            .into_iter()
            .filter_map(|element| element.label().map(|l| l.to_string()))
            .find(|l| l.ends_with(suffix))
    })
}

#[gpui_kit::test]
fn the_channel_header_opens_members_pinned_and_files(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    cx.simulate_resize(size(px(1400.), px(800.)));
    let members = label_ending(&mut cx, " members").expect("a members button");
    let pinned = label_ending(&mut cx, "pinned message")
        .or_else(|| label_ending(&mut cx, "pinned messages"))
        .unwrap_or_else(|| "Pinned messages".to_owned());
    for label in [members, pinned, "Channel files".to_owned()] {
        assert_eq!(pressed(&mut cx, &label), Some(false), "{label} starts up");
        click(&mut cx, &label);
        assert_eq!(
            pressed(&mut cx, &label),
            Some(true),
            "{label} shows its pane"
        );
        click(&mut cx, "Close");
        assert_eq!(
            pressed(&mut cx, &label),
            Some(false),
            "{label} with its pane closed"
        );
    }
}

#[gpui_kit::test]
fn the_header_buttons_outlast_the_name_then_fold_into_the_menu(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    cx.simulate_resize(size(px(860.), px(700.)));
    let group = starting(&mut cx, "Priya Nair, Sam Okafor, Lena Fischer").center();
    press(&mut cx, group, 1);
    release(&mut cx, group, 1);
    // The name truncates before the buttons give way.
    let title = find(&mut cx, "Channel menu");
    let files = find(&mut cx, "Channel files");
    assert!(title.right() <= files.left(), "{title:?} {files:?}");
    // Too narrow to keep some of the name beside them, they fold into the
    // channel's actions.
    cx.simulate_resize(size(px(420.), px(700.)));
    assert!(!shown(&mut cx, "Channel files"));
    click(&mut cx, "Channel actions");
    assert!(
        shown(&mut cx, "Channel files"),
        "the menu still offers them"
    );
}

/// The window controls end the window's top row in a place that fills the
/// window, whatever its detail side shows: Threads with no thread picked
/// (its list header ends mid-window), Threads with one open, and Drafts,
/// wide and narrow.
#[gpui_kit::test]
fn the_window_controls_stay_at_the_window_edge_in_threads_and_drafts(
    cx: &mut gpui_kit::TestAppContext,
) {
    if cfg!(target_os = "macos") {
        // Native traffic lights, on the left.
        return;
    }
    let mut cx = preview(cx);
    cx.simulate_resize(size(px(1400.), px(800.)));
    client_decorated(&mut cx);
    let at_the_edge = |cx: &mut VisualTestContext, place: &str| {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let right = frame_right(cx);
        let controls = cx
            .debug_bounds("window-controls")
            .unwrap_or_else(|| panic!("{place}: no window controls"));
        assert!(
            right - controls.right() < px(2.),
            "{place}: the controls end the top row: {controls:?} {right:?}"
        );
        assert!(
            controls.top() < px(40.),
            "{place}: on the top row: {controls:?}"
        );
    };
    at_the_edge(&mut cx, "the channel");
    click(&mut cx, "Threads");
    at_the_edge(&mut cx, "Threads, no thread picked");
    cx.simulate_resize(size(px(900.), px(700.)));
    at_the_edge(&mut cx, "Threads, no thread picked, narrow");
    cx.simulate_resize(size(px(1400.), px(800.)));
    // The first thread row, beside its author's picture (the rows aren't
    // labelled for queries; the picture is).
    let avatar = all(&mut cx, "Sam Okafor")
        .into_iter()
        .find(|bounds| bounds.left() > px(266.))
        .expect("the first thread's author");
    let row = point(avatar.right() + px(120.), avatar.center().y);
    cx.simulate_click(row, Modifiers::none());
    cx.run_until_parked();
    assert!(shown(&mut cx, "Following"), "the thread opened");
    at_the_edge(&mut cx, "Threads, a thread open");
    click(&mut cx, "Drafts");
    at_the_edge(&mut cx, "Drafts");
}

/// In a narrow window the right pane is a drawer over the channel. Once
/// Escape closes it, the drawer only fades out: the very next click, on
/// the channel's actions under the fading panel, opens their menu.
#[gpui_kit::test]
fn a_click_right_after_closing_the_right_pane_drawer_lands(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = preview(cx);
    cx.simulate_resize(size(px(700.), px(800.)));
    click(&mut cx, "Channel files");
    assert_eq!(pressed(&mut cx, "Channel files"), Some(true));
    // Let the drawer finish sliding in.
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(400));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let panel = cx
        .debug_bounds("drawer-panel")
        .expect("the pane is a drawer");
    let actions = find(&mut cx, "Channel actions");
    assert!(
        panel.contains(&actions.center()),
        "the drawer covers the channel's actions"
    );
    let saved = all(&mut cx, "Saved messages").len();
    cx.simulate_keystrokes("escape");
    assert_eq!(
        pressed(&mut cx, "Channel files"),
        Some(false),
        "Escape closes the pane"
    );
    // No clock moves on: the drawer is still fading out.
    assert!(cx.debug_bounds("drawer-panel").is_some());
    click(&mut cx, "Channel actions");
    assert!(
        all(&mut cx, "Saved messages").len() > saved,
        "the first click opens the channel's actions"
    );
}

#[gpui_kit::test]
fn no_post_shows_its_hover_bar_while_the_pointer_is_out_of_the_window(
    cx: &mut gpui_kit::TestAppContext,
) {
    let mut cx = preview(cx);
    cx.simulate_resize(size(px(1400.), px(800.)));
    // The window opens with the pointer somewhere it never said it entered.
    assert!(!shown(&mut cx, "More actions"), "a hover bar at startup");
    let post = find(&mut cx, "Following").center();
    cx.simulate_mouse_move(post, None, Modifiers::none());
    cx.run_until_parked();
    assert!(shown(&mut cx, "More actions"), "the post under the pointer");
    // Out of the window from over the post: its last place is still over
    // the post, and the next frames must not hover it again.
    cx.simulate_event(gpui_kit::MouseExitEvent {
        position: post,
        pressed_button: None,
        modifiers: Modifiers::none(),
    });
    cx.run_until_parked();
    assert!(!shown(&mut cx, "More actions"), "a hover bar after leaving");
    // And on the frames after, once the exit's refresh has been drawn.
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
    assert!(!shown(&mut cx, "More actions"), "a hover bar a frame later");
}
