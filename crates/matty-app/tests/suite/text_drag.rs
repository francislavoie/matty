//! Dragging text into the message box, from another app and from Matty's own
//! messages, with the pointer and through the events the platform sends.
use gpui_kit::test::ElementSnapshot;
use gpui_kit::{
    Bounds, DraggedText, ExternalPaths, FileDropEvent, Modifiers, MouseButton, MouseDownEvent,
    MouseUpEvent, Pixels, Point, TestAppContext, VisualTestContext, point, px, size,
};

use super::common::{self, Drive as _, primary};

fn open(cx: &mut TestAppContext) -> VisualTestContext {
    let (_, mut cx) = common::active_view(cx, "1");
    cx.simulate_resize(size(px(1400.), px(900.)));
    cx.settle();
    cx
}

/// The message boxes on screen: the channel's, and an edit's above it.
fn boxes(cx: &mut VisualTestContext) -> Vec<ElementSnapshot> {
    let mut boxes = cx.all("Message");
    boxes.sort_by(|a, b| a.bounds().top().partial_cmp(&b.bounds().top()).unwrap());
    boxes
}

fn draft(cx: &mut VisualTestContext) -> String {
    let composer = boxes(cx).pop().expect("the message box is there");
    composer.value().unwrap_or_default().to_string()
}

fn composer(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    boxes(cx).pop().expect("the message box is there").bounds()
}

/// Where the message with `text` in it is painted.
fn message(cx: &mut VisualTestContext, text: &str) -> Bounds<Pixels> {
    cx.update(|window, cx| {
        // One whole frame: what is painted stays recorded, wherever it was.
        gpui_kit::base::test_support::begin_frame(window);
        window.refresh();
        window.draw(cx).clear(cx);
        let texts = gpui_kit::base::test_support::texts(window);
        texts
            .iter()
            .find(|snapshot| snapshot.text().contains(text) && snapshot.visible())
            .unwrap_or_else(|| {
                let shown: Vec<&str> = texts.iter().map(|text| text.text()).collect();
                panic!("no message says {text:?}, only {shown:#?}")
            })
            .bounds()
    })
}

fn focus_composer(cx: &mut VisualTestContext) {
    let at = composer(cx).center();
    click(cx, at, 1);
}

fn press(cx: &mut VisualTestContext, at: Point<Pixels>, click_count: usize) {
    cx.simulate_event(MouseDownEvent {
        position: at,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count,
        first_mouse: false,
    });
    cx.settle();
}

fn release(cx: &mut VisualTestContext, at: Point<Pixels>, click_count: usize) {
    cx.simulate_event(MouseUpEvent {
        position: at,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count,
    });
    cx.settle();
}

fn click(cx: &mut VisualTestContext, at: Point<Pixels>, click_count: usize) {
    cx.simulate_mouse_move(at, None, Modifiers::none());
    press(cx, at, click_count);
    release(cx, at, click_count);
}

fn drag_to(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::none());
    cx.settle();
}

fn drag_in(cx: &mut VisualTestContext, text: &str, at: Point<Pixels>) {
    cx.simulate_event(FileDropEvent::TextEntered {
        position: at,
        text: DraggedText::new(text.to_string()),
    });
    cx.settle();
}

fn drop_at(cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_event(FileDropEvent::Submit { position: at });
    cx.settle();
}

/// Whether another app is told that a drop at `at` would do something.
fn accepts(cx: &mut VisualTestContext, at: Point<Pixels>) -> bool {
    use gpui_kit::InputEvent as _;
    cx.update(|window, cx| {
        window
            .dispatch_event(
                FileDropEvent::Pending { position: at }.to_platform_input(),
                cx,
            )
            .accepts_drop
    })
}

fn is_dragging(cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| cx.has_active_drag())
}

#[gpui_kit::test]
fn text_from_another_app_goes_in_where_it_is_dropped(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    focus_composer(&mut cx);
    cx.simulate_input("one two");
    cx.settle();

    // The start of the box is before its first letter.
    let start = point(
        composer(&mut cx).left() + px(1.),
        composer(&mut cx).center().y,
    );
    drag_in(&mut cx, "zero ", start);
    assert!(accepts(&mut cx, start));
    drop_at(&mut cx, start);
    assert_eq!(draft(&mut cx), "zero one two");
    // It is typed in, not sent.
    cx.simulate_input("and a half ");
    assert_eq!(draft(&mut cx), "zero and a half one two");
    cx.simulate_keystrokes(&primary("z"));
    cx.simulate_keystrokes(&primary("z"));
    cx.settle();
    assert_eq!(draft(&mut cx), "one two", "one step takes the drop back");
}

#[gpui_kit::test]
fn text_dropped_on_the_channel_goes_in_at_the_caret(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    focus_composer(&mut cx);
    cx.simulate_input("see ");
    cx.settle();
    let transcript = message(&mut cx, "Here is the doc Jonas").center();
    drag_in(
        &mut cx,
        "https://example.com/post?id=7&fbclid=abc",
        transcript,
    );
    assert!(accepts(&mut cx, transcript));
    // The sidebar takes no text.
    assert!(!accepts(&mut cx, point(px(60.), px(500.))));
    assert!(accepts(&mut cx, transcript));
    drop_at(&mut cx, transcript);
    assert_eq!(
        draft(&mut cx),
        "see https://example.com/post?id=7",
        "an address loses its tracking, as when it is pasted"
    );
}

#[gpui_kit::test]
fn files_are_still_uploaded(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let path = std::env::temp_dir().join("matty-text-drag-test.txt");
    std::fs::write(&path, "notes").unwrap();
    let transcript = message(&mut cx, "Here is the doc Jonas").center();
    cx.simulate_event(FileDropEvent::Entered {
        position: transcript,
        paths: ExternalPaths(vec![path.clone()].into()),
    });
    cx.settle();
    assert!(accepts(&mut cx, transcript));
    drop_at(&mut cx, transcript);
    assert_eq!(draft(&mut cx), "");
    assert!(
        cx.update(|window, _| {
            gpui_kit::base::test_support::texts(window)
                .iter()
                .any(|text| text.text().contains("matty-text-drag-test"))
                || {
                    use gpui_kit::test::TestQueryExt as _;
                    window.elements().iter().any(|element| {
                        element
                            .label()
                            .is_some_and(|label| label.contains("matty-text-drag-test"))
                    })
                }
        }),
        "the file is in the tray"
    );
    std::fs::remove_file(path).ok();
}

#[gpui_kit::test]
fn selected_text_of_a_message_drags_into_the_box(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let body = message(&mut cx, "Here is the doc Jonas");
    let word = point(body.left() + px(12.), body.top() + px(8.));
    click(&mut cx, word, 2);
    let selected = |cx: &mut VisualTestContext| {
        let text = cx.update(gpui_kit::base::TextSelection::selected_text);
        text.trim().to_string()
    };
    assert_eq!(selected(&mut cx), "Here");

    // Let go over the messages, it does nothing.
    let nearby = word + point(px(60.), px(-40.));
    press(&mut cx, word, 1);
    drag_to(&mut cx, nearby);
    assert!(is_dragging(&mut cx));
    release(&mut cx, nearby, 1);
    assert_eq!(draft(&mut cx), "");
    assert_eq!(selected(&mut cx), "Here", "still selected");

    let into = composer(&mut cx).center();
    press(&mut cx, word, 1);
    drag_to(&mut cx, into);
    cx.simulate_keystrokes("escape");
    cx.settle();
    assert!(!is_dragging(&mut cx));
    release(&mut cx, into, 1);
    assert_eq!(draft(&mut cx), "");

    press(&mut cx, word, 1);
    drag_to(&mut cx, into);
    release(&mut cx, into, 1);
    assert_eq!(draft(&mut cx), "Here");
    cx.simulate_input("!");
    assert_eq!(draft(&mut cx), "Here!", "the box has the focus");
}

/// A selection over several messages carries what Copy writes: names and
/// times, and no trace of the markers that carry them.
#[gpui_kit::test]
fn a_selection_of_messages_drags_as_it_copies(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    let first = message(&mut cx, "Here is the doc Jonas");
    let last = message(&mut cx, "On it. Code blocks");
    let from = point(first.left() + px(1.), first.top() + px(8.));
    let to = point(last.left() + px(120.), last.top() + px(8.));
    press(&mut cx, from, 1);
    drag_to(&mut cx, to);
    release(&mut cx, to, 1);
    cx.simulate_keystrokes(&primary("c"));
    let copied = cx
        .update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()))
        .unwrap();
    assert!(copied.contains("Here") && copied.contains("On it"));

    let into = composer(&mut cx).center();
    press(&mut cx, from + point(px(12.), px(0.)), 1);
    drag_to(&mut cx, into);
    release(&mut cx, into, 1);
    assert_eq!(draft(&mut cx), copied);
}

#[gpui_kit::test]
fn an_edited_message_and_a_draft_take_text_where_it_is_dropped(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    focus_composer(&mut cx);
    cx.simulate_keystrokes("up");
    cx.settle();
    let edit = boxes(&mut cx).remove(0);
    let before = edit.value().unwrap().to_string();
    assert!(!before.is_empty(), "the edit box opened");
    let start = point(edit.bounds().left() + px(1.), edit.bounds().top() + px(10.));
    drag_in(&mut cx, "Note: ", start);
    drop_at(&mut cx, start);
    let after = boxes(&mut cx).remove(0).value().unwrap().to_string();
    assert_eq!(after, format!("Note: {before}"));
}

/// The box to reply in a thread takes text as the channel's does, and only
/// it: the channel's draft stays as it is.
#[gpui_kit::test]
fn a_reply_takes_text_where_it_is_dropped(cx: &mut TestAppContext) {
    let mut cx = open(cx);
    focus_composer(&mut cx);
    cx.write_and_settle("for the channel");
    cx.click_starting("Open thread, 2 replies");
    cx.settle();
    let reply = |cx: &mut VisualTestContext| {
        let mut boxes = cx.all("Message");
        boxes.retain(|one| one.value() != Some("for the channel"));
        assert_eq!(boxes.len(), 1, "one box to reply in");
        boxes.remove(0)
    };
    cx.write_and_settle("one two");
    assert_eq!(reply(&mut cx).value(), Some("one two"));

    let bounds = reply(&mut cx).bounds();
    let start = point(bounds.left() + px(1.), bounds.center().y);
    drag_in(&mut cx, "zero ", start);
    assert!(accepts(&mut cx, start));
    drop_at(&mut cx, start);
    assert_eq!(reply(&mut cx).value(), Some("zero one two"));

    // On the thread's messages it goes in at the caret, which is where the
    // last drop left it.
    let above = point(bounds.center().x, bounds.top() - px(200.));
    drag_in(&mut cx, "and ", above);
    assert!(accepts(&mut cx, above));
    drop_at(&mut cx, above);
    assert_eq!(reply(&mut cx).value(), Some("zero and one two"));
    assert_eq!(
        cx.all("Message")
            .iter()
            .filter(|one| one.value() == Some("for the channel"))
            .count(),
        1,
        "the channel's draft is as it was"
    );
}
