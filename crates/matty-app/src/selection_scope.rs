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
    MouseDownEvent, ParentElement as _, Styled as _, canvas, div,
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
    /// The innermost pane under the press being dispatched.
    static PRESSED: Cell<Option<TextSelectionScopeId>> = const { Cell::new(None) };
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
        .capture_any_mouse_down(move |event, _, _| {
            if event.button == MouseButton::Left {
                PRESSED.set(Some(scope.id));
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
                    let scope = PRESSED.take().unwrap_or_default();
                    TextSelection::activate_scope(scope, window, cx);
                }
            });
        },
    )
    .absolute()
    .size_0()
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
