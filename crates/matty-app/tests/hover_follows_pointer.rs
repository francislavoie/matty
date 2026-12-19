//! A hover style that layout applies (a sidebar row's text color, which its
//! label inherits) agrees with the one paint applies (its background) after
//! every move of the pointer: a flick that jumps rows in one move, a list
//! that moves under a still pointer, and the pointer leaving the window.
//! GPUI paints hover from the frame's hit test but lays it out from a flag
//! that only mouse moves used to update (`patches/gpui/15-*`), so the text
//! could stay highlighted after the background had gone.
//!
//! Text color can't be read back in a test, so the rows here widen on hover
//! instead: width is laid out the same way.
#![allow(clippy::unwrap_used)]

use gpui_kit::{
    Context, InteractiveElement as _, IntoElement, Modifiers, ParentElement as _, Pixels, Render,
    Styled as _, VisualTestContext, Window, canvas, div, point, px,
};
use std::{cell::Cell, rc::Rc};

const ROW: f32 = 30.;

/// Three rows, A to C, each 200px wide and 220px while hovered.
struct Rows {
    /// How far the list has scrolled, in rows.
    offset: f32,
    widths: [Rc<Cell<Pixels>>; 3],
}

impl Render for Rows {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .relative()
            .children(self.widths.iter().enumerate().map(|(index, width)| {
                let width = width.clone();
                div()
                    .id(("row", index))
                    .absolute()
                    .left_0()
                    .top(px(ROW * (index as f32 - self.offset)))
                    .h(px(ROW))
                    .w(px(200.))
                    .hover(|style| style.w(px(220.)))
                    .child(
                        canvas(
                            move |bounds, _, _| width.set(bounds.size.width),
                            |_, _, _, _| {},
                        )
                        .size_full(),
                    )
            }))
    }
}

fn hovered(widths: &[Rc<Cell<Pixels>>; 3]) -> Vec<bool> {
    widths.iter().map(|width| width.get() > px(200.)).collect()
}

fn draw(cx: &mut VisualTestContext) {
    for _ in 0..2 {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();
    }
}

#[gpui_kit::test]
fn laid_out_hover_follows_the_pointer_out_of_rows_and_the_window(
    cx: &mut gpui_kit::TestAppContext,
) {
    let widths: [Rc<Cell<Pixels>>; 3] = Default::default();
    let (rows, cx) = cx.add_window_view({
        let widths = widths.clone();
        move |_, _| Rows { offset: 0., widths }
    });
    draw(cx);
    assert_eq!(hovered(&widths), [false, false, false]);

    let row = |index: f32| point(px(100.), px(ROW * index + ROW / 2.));
    cx.simulate_mouse_move(row(0.), None, Modifiers::none());
    draw(cx);
    assert_eq!(hovered(&widths), [true, false, false], "on A");

    // A flick: one move from A to C, past B.
    cx.simulate_mouse_move(row(2.), None, Modifiers::none());
    draw(cx);
    assert_eq!(hovered(&widths), [false, false, true], "jumped to C");

    // The list moves a row down under the still pointer: B is under it now.
    cx.update(|_, cx| {
        rows.update(cx, |rows, cx| {
            rows.offset = -1.;
            cx.notify();
        })
    });
    draw(cx);
    assert_eq!(
        hovered(&widths),
        [false, true, false],
        "B moved under the pointer"
    );

    // Out of the window from over B, with no move after.
    cx.simulate_event(gpui_kit::MouseExitEvent {
        position: row(2.),
        pressed_button: None,
        modifiers: Modifiers::none(),
    });
    draw(cx);
    assert_eq!(hovered(&widths), [false, false, false], "left the window");
}
