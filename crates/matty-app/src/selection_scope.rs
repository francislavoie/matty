//! Keeps a text selection inside the pane it starts in. The window is one
//! selection root, so without this a drag from the channel reached into the
//! thread pane beside it whenever the pointer crossed over, even onto a
//! control such as the reply box. Each pane is its own selection scope; a
//! press makes the scope of the innermost pane under it the window's active
//! one, or the window's own scope outside the panes (a dialog, a toast).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;

use gpui_kit::base::{ElementExt as _, TextSelection, TextSelectionScopeId};
use gpui_kit::{
    AnyElement, DispatchPhase, EntityId, InteractiveElement as _, IntoElement, MouseButton,
    MouseDownEvent, ParentElement as _, Styled as _, canvas, div,
};

thread_local! {
    /// Each pane's scope, by the view it shows.
    static SCOPES: RefCell<HashMap<EntityId, TextSelectionScopeId>> = RefCell::default();
    /// The innermost pane under the press being dispatched.
    static PRESSED: Cell<Option<TextSelectionScopeId>> = const { Cell::new(None) };
}

fn scope_of(view: EntityId) -> TextSelectionScopeId {
    SCOPES.with_borrow_mut(|scopes| *scopes.entry(view).or_insert_with(TextSelectionScopeId::new))
}

/// `pane`, the element showing `view`, as a selection scope of its own.
pub(crate) fn pane(view: EntityId, pane: AnyElement) -> AnyElement {
    let scope = scope_of(view);
    div()
        .size_full()
        // An inner pane hears the press after the panes around it.
        .capture_any_mouse_down(move |event, _, _| {
            if event.button == MouseButton::Left {
                PRESSED.set(Some(scope));
            }
        })
        .child(pane)
        .text_selection_scope(scope)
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
