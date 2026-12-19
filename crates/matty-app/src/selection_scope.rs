//! Keeps a text selection inside the pane it starts in. The window is one
//! selection root, so without this a drag from the channel reached into the
//! thread pane beside it whenever the pointer crossed over, even onto a
//! control such as the reply box. Each pane is its own selection scope; a
//! press makes the scope of the innermost pane under it the window's active
//! one, or the window's own scope outside the panes (a dialog, a toast).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use gpui_kit::base::{ElementExt as _, TextSelection, TextSelectionScopeId};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{
    AnyElement, DispatchPhase, Entity, EntityId, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, ParentElement as _, Pixels, Point, Styled as _, Window, WindowId, canvas, div,
};

/// A pane's scope, and whether it goes when the pane's view is released.
#[derive(Clone, Copy)]
struct Scope {
    id: TextSelectionScopeId,
    releases: bool,
}

thread_local! {
    /// Each pane's scope, by the view it shows, until that view is released.
    static SCOPES: RefCell<HashMap<EntityId, Scope>> = RefCell::default();
    /// The innermost pane under the press being dispatched, with the
    /// window and position of that press.
    static PRESSED: Cell<Option<Pressed>> = const { Cell::new(None) };
}

/// A press a pane heard, for [`outside_panes`] to match to the press it
/// hears: a pane drawn in a window without it (a pop-out) leaves its press
/// here, and that press must not pick the scope of a later one.
#[derive(Clone, Copy)]
struct Pressed {
    scope: TextSelectionScopeId,
    window: WindowId,
    position: Point<Pixels>,
}

/// The scope of the pane under `event`: the innermost pane that heard this
/// same press, or the window's own scope. Whatever a pane left from another
/// press is dropped.
fn scope_for_press(event: &MouseDownEvent, window: &Window) -> TextSelectionScopeId {
    PRESSED
        .take()
        .filter(|pressed| {
            pressed.window == window.window_handle().window_id()
                && pressed.position == event.position
        })
        .map(|pressed| pressed.scope)
        .unwrap_or_default()
}

fn scope_of(view: EntityId) -> Scope {
    SCOPES.with_borrow_mut(|scopes| {
        *scopes.entry(view).or_insert_with(|| Scope {
            id: TextSelectionScopeId::new(),
            releases: false,
        })
    })
}

/// `pane`, the element showing `view`, as a selection scope of its own. The
/// scope goes as the view is released (a pane or pop-out closed).
pub(crate) fn pane<V: 'static>(view: &Entity<V>, pane: AnyElement) -> AnyElement {
    let id = view.entity_id();
    let scope = scope_of(id);
    let view = view.downgrade();
    div()
        .size_full()
        // An inner pane hears the press after the panes around it.
        .capture_any_mouse_down(move |event, window, _| {
            if event.button == MouseButton::Left {
                PRESSED.set(Some(Pressed {
                    scope: scope.id,
                    window: window.window_handle().window_id(),
                    position: event.position,
                }));
            }
        })
        .child(pane)
        // Once, the first time the pane draws: forget the scope when the view
        // goes.
        .when(!scope.releases, |pane| {
            pane.child(
                canvas(
                    move |_, _, cx| {
                        let Some(view) = view.upgrade() else {
                            return;
                        };
                        cx.observe_release(&view, move |_, _| {
                            SCOPES.with_borrow_mut(|scopes| scopes.remove(&id));
                        })
                        .detach();
                        SCOPES.with_borrow_mut(|scopes| {
                            if let Some(scope) = scopes.get_mut(&id) {
                                scope.releases = true;
                            }
                        });
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_0(),
            )
        })
        .text_selection_scope(scope.id)
        .into_any_element()
}

/// Makes the scope of the pane under a press active, before the window's
/// selection layer starts a selection as the press bubbles back up. Render
/// it after every pane: capture listeners run in paint order, so it hears
/// the press after them. Changing the scope clears the selection, so it
/// changes only once per press, and a Shift+click in the pane holding the
/// selection still extends it.
pub(crate) fn outside_panes() -> impl IntoElement {
    canvas(
        |_, _, _| {},
        |_, _, window, _| {
            window.on_mouse_event(|event: &MouseDownEvent, phase, window, cx| {
                if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
                    let scope = scope_for_press(event, window);
                    #[cfg(test)]
                    ACTIVATED.set(Some(scope));
                    TextSelection::activate_scope(scope, window, cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
}

#[cfg(test)]
thread_local! {
    /// The scope [`outside_panes`] last made active.
    static ACTIVATED: Cell<Option<TextSelectionScopeId>> = const { Cell::new(None) };
}

#[cfg(test)]
mod tests {
    use gpui_kit::{AppContext as _, Context, IntoElement, Render, Window, div};

    struct Pane;

    impl Render for Pane {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    struct Host(Option<gpui_kit::Entity<Pane>>);

    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            use gpui_kit::{ParentElement as _, Styled as _};
            let pane = self
                .0
                .as_ref()
                .map(|pane| super::pane(pane, pane.clone().into_any_element()));
            div().size_full().children(pane)
        }
    }

    /// A window with panes and [`super::outside_panes`], as the main window.
    struct Main(gpui_kit::Entity<Pane>);

    impl Render for Main {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            use gpui_kit::{ParentElement as _, Styled as _};
            div()
                .size_full()
                .child(
                    div()
                        .w(gpui_kit::px(100.))
                        .h(gpui_kit::px(100.))
                        .child(super::pane(&self.0, self.0.clone().into_any_element())),
                )
                .child(super::outside_panes())
        }
    }

    /// A press on a pane drawn in a window without `outside_panes` (a
    /// pop-out) leaves no scope behind for the next press elsewhere: a press
    /// outside the main window's panes makes the window's own scope active,
    /// and a press on one of its panes makes that pane's active.
    #[gpui_kit::test]
    fn a_press_in_a_pop_out_pane_does_not_carry_its_scope_over(cx: &mut gpui_kit::TestAppContext) {
        use gpui_kit::{Modifiers, MouseButton, point, px};
        let (_, popout) = cx.add_window_view(|_, cx| Host(Some(cx.new(|_| Pane))));
        popout.update(|window, cx| window.draw(cx).clear(cx));
        popout.simulate_mouse_down(
            point(px(10.), px(10.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        popout.simulate_mouse_up(
            point(px(10.), px(10.)),
            MouseButton::Left,
            Modifiers::none(),
        );
        assert!(
            super::PRESSED.get().is_some(),
            "the pop-out's pane heard its press"
        );

        let (main, cx) = cx.add_window_view(|_, cx| Main(cx.new(|_| Pane)));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let press = |at, cx: &mut gpui_kit::VisualTestContext| {
            cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
            cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::none());
            super::ACTIVATED.take()
        };
        assert_eq!(
            press(point(px(300.), px(300.)), cx),
            Some(Default::default()),
            "outside the panes: the window's own scope"
        );
        let pane = main.read_with(cx, |main, _| main.0.entity_id());
        assert_eq!(
            press(point(px(50.), px(50.)), cx),
            Some(super::scope_of(pane).id),
            "on the pane: its scope"
        );
    }

    /// A pane's scope goes as its view is released, with nothing else to
    /// draw or press first, as when a pop-out closes.
    #[gpui_kit::test]
    fn a_panes_scope_goes_with_its_view(cx: &mut gpui_kit::TestAppContext) {
        let (host, cx) = cx.add_window_view(|_, cx| Host(Some(cx.new(|_| Pane))));
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let id = host.read_with(cx, |host, _| host.0.as_ref().unwrap().entity_id());
        assert!(super::SCOPES.with_borrow(|scopes| scopes.contains_key(&id)));
        host.update(cx, |host, cx| {
            host.0 = None;
            cx.notify();
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.run_until_parked();
        assert!(!super::SCOPES.with_borrow(|scopes| scopes.contains_key(&id)));
    }
}
