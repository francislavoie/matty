//! A mouse wheel over a code block scrolls the transcript, and the block
//! never moves sideways unless its code is wider than it is.
#![allow(clippy::unwrap_used)]

use gpui_kit::{AnyView, Bounds, IntoElement, Pixels, Render, VisualTestContext};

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

fn open(cx: &mut gpui_kit::TestAppContext, preview: &str) -> VisualTestContext {
    matty_app::preview::set(preview.into());
    cx.update(matty_app::test_support::init);
    let window = cx.add_window(|window, cx| Root(matty_app::test_support::main_window(window, cx)));
    let cx = VisualTestContext::from_window(window.into(), cx);
    cx.run_until_parked();
    cx
}

/// The copy button in the corner of the preview's code block.
fn copy_button(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, _| {
        use gpui_kit::test::TestQueryExt as _;
        window.find_by_label("Copy code").bounds()
    })
}

fn wheel(cx: &mut VisualTestContext, at: gpui_kit::Point<Pixels>, x: f32, y: f32) {
    cx.simulate_event(gpui_kit::ScrollEvent {
        position: at,
        delta: gpui_kit::ScrollDelta::Pixels(gpui_kit::point(gpui_kit::px(x), gpui_kit::px(y))),
        ..Default::default()
    });
    cx.run_until_parked();
}

#[gpui_kit::test]
fn wheel_over_a_short_code_block_scrolls_the_transcript(cx: &mut gpui_kit::TestAppContext) {
    let mut cx = open(cx, "activity");
    // The channel opens at its "New messages" line, with the code block in
    // view and messages below it.
    let button = copy_button(&mut cx);
    // Inside the block, left of its corner.
    let over_code = gpui_kit::point(button.left() - gpui_kit::px(60.), button.center().y);

    // Down and back up: the transcript moves, the block doesn't move sideways.
    wheel(&mut cx, over_code, 0., -40.);
    let down = copy_button(&mut cx);
    assert_eq!(down.left(), button.left());
    assert!(down.top() < button.top(), "{down:?} {button:?}");

    wheel(&mut cx, over_code, 0., 40.);
    assert_eq!(copy_button(&mut cx), button);

    // A trackpad swipe is rarely axis-pure: a sideways wobble while
    // scrolling down still leaves the block where it is.
    wheel(&mut cx, over_code, -3., -40.);
    let down = copy_button(&mut cx);
    assert_eq!(down.left(), button.left());
    assert!(down.top() < button.top(), "{down:?} {button:?}");
    wheel(&mut cx, over_code, 0., 40.);
    assert_eq!(copy_button(&mut cx), button);

    // Its code fits, so a sideways wheel has nothing to scroll either.
    wheel(&mut cx, over_code, -40., 0.);
    assert_eq!(copy_button(&mut cx), button);
}

#[gpui_kit::test]
fn wheel_past_the_end_over_a_code_block_leaves_it_in_place(cx: &mut gpui_kit::TestAppContext) {
    // #general ends a couple of messages after its code block.
    let mut cx = open(cx, "1");
    let transcript = cx.update(|window, _| {
        let size = window.viewport_size();
        gpui_kit::point(size.width * 0.6, size.height * 0.5)
    });
    for _ in 0..10 {
        wheel(&mut cx, transcript, 0., -300.);
    }
    let button = copy_button(&mut cx);
    let over_code = gpui_kit::point(button.left() - gpui_kit::px(60.), button.center().y);

    // The transcript has nowhere to go; neither does the block.
    wheel(&mut cx, over_code, 0., -40.);
    assert_eq!(copy_button(&mut cx), button);
}
