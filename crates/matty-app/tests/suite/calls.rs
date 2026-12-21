//! Calls in the window, used the way they are: with the pointer and the
//! keyboard. The preview's calls stand in for a server's.

use std::time::Duration;

use crate::common::{self, Drive as _};
use gpui_kit::{Bounds, Pixels, TestAppContext, VisualTestContext, point, px, size};

/// The window over the calls `preview` names.
fn open(cx: &mut TestAppContext, preview: &str) -> VisualTestContext {
    let (_, mut cx) = common::active_view(cx, preview);
    cx.settle();
    cx
}

/// Moves the pointer to `label` and clicks.
#[track_caller]
fn click(cx: &mut VisualTestContext, label: &str) {
    let at = cx.center(label);
    cx.click_at(at);
}

/// Whether the last frame has the part of the window named `selector`.
fn drawn(cx: &mut VisualTestContext, selector: &'static str) -> bool {
    cx.debug_bounds(selector).is_some()
}

/// Whether what `shown` finds leaves, which takes a moment of real time.
fn gone(cx: &mut VisualTestContext, shown: impl Fn(&mut VisualTestContext) -> bool) -> bool {
    (0..40).any(|_| {
        std::thread::sleep(Duration::from_millis(50));
        cx.settle();
        !shown(cx)
    })
}

const BAR: &str = "calls.bar";
const PILL: &str = "calls.pill";
const JOIN: &str = "Join the call, 3 people in it";

#[gpui_kit::test]
fn the_bar_mutes_lists_people_and_leaves(cx: &mut TestAppContext) {
    let cx = &mut open(cx, "call");
    assert!(drawn(cx, BAR));
    assert!(!cx.has(JOIN), "no Join for the call the user is in");
    // Between the channels and the account, over the room kept for it.
    let bar = cx.debug_bounds(BAR).unwrap();
    let account = cx.bounds("Settings");
    assert!(bar.bottom() <= account.top() && bar.size.height > px(80.));
    assert!(
        account.top() - bar.bottom() < px(20.),
        "{bar:?} {account:?}"
    );

    // Joined muted, as Settings has it.
    click(cx, "Unmute");
    assert!(cx.has("Mute") && !cx.has("Unmute"));

    click(cx, "4 people in the call");
    assert!(drawn(cx, "calls.person: Sam Okafor, host, talking"));
    assert!(drawn(cx, "calls.person: Lena Fischer, muted"));
    assert!(drawn(cx, "calls.person: Arya, you, not muted"));
    cx.press_and_settle("escape");
    assert!(!drawn(cx, "calls.person: Lena Fischer, muted"));

    click(cx, "Leave");
    assert!(!drawn(cx, BAR));
    // It goes on without the user, who can go back.
    click(cx, JOIN);
    assert!(drawn(cx, BAR) && cx.has("Unmute"));
}

#[gpui_kit::test]
fn a_call_outlives_the_channel_and_its_name_goes_back(cx: &mut TestAppContext) {
    let cx = &mut open(cx, "call");
    click(cx, "random");
    assert!(drawn(cx, BAR), "still in the call");
    assert!(
        !cx.has("Start a call"),
        "starting one would end the call by a click"
    );
    click(cx, "Go to general");
    assert_eq!(cx.open_row(), "general");
}

#[gpui_kit::test]
fn without_the_sidebar_the_call_is_in_the_header(cx: &mut TestAppContext) {
    let cx = &mut open(cx, "call");
    click(cx, "Toggle sidebar");
    cx.rest_at(point(px(700.), px(400.)));
    cx.settle();
    assert!(drawn(cx, PILL) && !drawn(cx, BAR), "the header has it");
    let pill = cx.debug_bounds(PILL).unwrap();
    let info = cx.bounds("Channel info");
    assert!(pill.bottom() <= px(46.) && pill.left() >= info.right());
    click(cx, "Unmute");
    click(cx, "Mute");
    click(cx, "Leave");
    assert!(!drawn(cx, PILL));
}

#[cfg(feature = "calls")]
#[gpui_kit::test]
fn the_keys_work_while_writing(cx: &mut TestAppContext) {
    let cx = &mut open(cx, "call");
    click(cx, "Message");
    cx.press_and_settle(&common::primary("shift-space"));
    assert!(cx.has("Mute"));
    click(cx, "Leave");
    click(cx, "Message");
    cx.press_and_settle(&common::primary("alt-s"));
    assert!(drawn(cx, BAR));
}

const PEOPLE: &str = "8 people in the call: Sam Okafor, Priya Nair, Lena Fischer, \
    Noor Haddad, Mateo Rossi, Aiko Tanaka, Tom Becker and Inês Duarte";

/// A call with eight people; the channel opens at its new messages, and the
/// call's card is the latest.
fn open_at_the_card(cx: &mut TestAppContext) -> VisualTestContext {
    let mut cx = open(cx, "call-offer-many");
    click(&mut cx, "Jump to latest");
    cx
}

#[gpui_kit::test]
fn the_card_shows_faces_and_lists_everyone(cx: &mut TestAppContext) {
    let cx = &mut open_at_the_card(cx);
    assert!(cx.has(PEOPLE), "read with every name");
    assert!(drawn(cx, "avatar-group-overflow"), "five faces, then +3");
    click(cx, PEOPLE);
    assert!(drawn(cx, "calls.person: Sam Okafor, host, not muted"));
    assert!(drawn(cx, "calls.person: Inês Duarte, muted"));
    cx.press_and_settle("escape");
    assert!(!drawn(cx, "calls.person: Inês Duarte, muted"));

    // And without a pointer: the button has the focus again.
    cx.press_and_settle("enter");
    assert!(drawn(cx, "calls.person: Inês Duarte, muted"));
}

#[gpui_kit::test]
fn joining_from_the_card_adds_the_user(cx: &mut TestAppContext) {
    let cx = &mut open_at_the_card(cx);
    click(cx, "Join");
    assert!(cx.has("9 people in the call"));
    assert!(!cx.has(PEOPLE), "the card counts the user too");
}

#[gpui_kit::test]
fn the_faces_line_up_with_the_title_and_name_themselves(cx: &mut TestAppContext) {
    let cx = &mut open_at_the_card(cx);
    let title = cx.debug_bounds("calls.card.title").unwrap();
    let button = cx.bounds(PEOPLE);
    // The button's border and the ring around the face are 3px.
    assert_eq!(button.left() + px(3.), title.left());
    let hover = |x: f32, cx: &mut VisualTestContext| {
        cx.rest_at(point(button.left() + px(x), button.center().y));
        cx.settle();
        cx.debug_bounds("tooltip-label").expect("a tooltip").size
    };
    let (sam, rest) = (hover(8., cx), hover(118., cx));
    assert_eq!(rest.height, sam.height * 3., "the three behind +3");
}

fn rings(cx: &mut VisualTestContext) -> bool {
    cx.has("Ignore")
}

#[gpui_kit::test]
fn answering_joins_and_stops_the_ringing(cx: &mut TestAppContext) {
    let cx = &mut open(cx, "call-ring");
    assert!(rings(cx));
    click(cx, "Join");
    assert!(gone(cx, rings));
    assert!(cx.has("Go to Priya Nair"));
}

#[gpui_kit::test]
fn ignoring_stops_it_for_good(cx: &mut TestAppContext) {
    let cx = &mut open(cx, "call-ring");
    click(cx, "Ignore");
    assert!(gone(cx, rings));
    assert!(!cx.has("Go to Priya Nair"));
}

#[gpui_kit::test]
fn an_unanswered_call_stops_ringing_by_itself(cx: &mut TestAppContext) {
    let cx = &mut open(cx, "call-ring");
    assert!(rings(cx));
    cx.executor().advance_clock(Duration::from_secs(31));
    cx.settle();
    assert!(gone(cx, rings));
}

/// The one alert on screen, which is the card.
fn card(cx: &mut VisualTestContext) -> Bounds<Pixels> {
    let mut seen = cx.seen();
    seen.retain(|element| element.role() == Some(gpui_kit::Role::Alert));
    assert_eq!(seen.len(), 1);
    seen[0].bounds()
}

#[gpui_kit::test]
fn the_card_is_at_the_top_in_the_middle_below_the_header(cx: &mut TestAppContext) {
    let cx = &mut open(cx, "call-ring");
    for (width, height) in [(1600., 900.), (1200., 800.), (760., 700.), (480., 600.)] {
        cx.simulate_resize(size(px(width), px(height)));
        cx.settle();
        let card = card(cx);
        let (top, middle) = (f32::from(card.top()), f32::from(card.center().x));
        // The header's 46px have the window's buttons and drag it.
        assert!((46. ..64.).contains(&top), "{width}: {card:?}");
        assert!((middle - width / 2.).abs() < 1., "{width}: {card:?}");
        assert!(card.left() >= px(0.) && card.right() <= px(width));
        // Clear of the composer, and of the corner with the call bar.
        assert!(card.bottom() < px(height / 2.), "{width}: {card:?}");
        assert!(cx.bounds("Toggle sidebar").bottom() <= card.top());
        let face = cx.debug_bounds("calls.ring.face");
        let face = face.expect("the caller's face");
        assert!(card.contains(&face.center()));
    }
    // The header's buttons still work beside it.
    click(cx, "Toggle sidebar");
    click(cx, "Join");
    assert!(gone(cx, rings));
}

/// The button of the notice about talking while muted, with its keys.
#[cfg(feature = "calls")]
fn unmute(cx: &mut VisualTestContext) -> Option<String> {
    let mut labels = cx.labels().into_iter();
    labels.find(|label| label.starts_with("Unmute  "))
}

#[cfg(feature = "calls")]
#[gpui_kit::test]
fn the_notice_unmutes(cx: &mut TestAppContext) {
    let cx = &mut open(cx, "call-notice");
    let button = unmute(cx).expect("the notice, with the shortcut");
    // Clear of the call bar, whose own button stays in reach.
    let notice = cx.bounds(&button);
    let bar = cx.debug_bounds(BAR).unwrap();
    assert!(notice.bottom() < bar.top());
    click(cx, &button);
    assert!(cx.has("Mute"));
    assert!(gone(cx, |cx| unmute(cx).is_some()));
}

#[cfg(feature = "calls")]
#[gpui_kit::test]
fn unmuting_elsewhere_takes_the_notice_away(cx: &mut TestAppContext) {
    let cx = &mut open(cx, "call-notice");
    assert!(unmute(cx).is_some());
    click(cx, "Unmute");
    assert!(cx.has("Mute"));
    assert!(gone(cx, |cx| unmute(cx).is_some()));
}

const SHARING: &str = "calls.sharing: Sam Okafor is sharing their screen";
const VIEW: &str = "View Sam Okafor's screen in your browser";
const CALL: &str = "https://chat.example.com/matty/channels/general?join_call=true";

#[gpui_kit::test]
fn the_bar_says_who_shares_and_opens_the_browser(cx: &mut TestAppContext) {
    let cx = &mut open(cx, "call-share");
    assert!(drawn(cx, SHARING));
    click(cx, VIEW);
    assert_eq!(cx.opened_url().as_deref(), Some(CALL));
    assert!(drawn(cx, BAR), "the browser has not joined yet");
    click(cx, "Leave");
    assert!(!drawn(cx, SHARING));
}

#[gpui_kit::test]
fn sharing_ones_own_screen_starts_in_the_browser_too(cx: &mut TestAppContext) {
    let cx = &mut open(cx, "call-share");
    click(cx, "Open in browser to share your screen");
    assert_eq!(cx.opened_url().as_deref(), Some(CALL));
    // Without the sidebar, the header's button says who shares.
    click(cx, "Toggle sidebar");
    assert!(cx.has(VIEW));
}
