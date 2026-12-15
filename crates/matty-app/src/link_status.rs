//! Where the link under the pointer goes, shown at the bottom-left as
//! browsers show it, rather than in a tooltip that follows the pointer: on
//! the line under the composer of the pane the link is in, over the
//! "is typing" text while a link is hovered.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::{
    App, Bounds, Context, Global, InteractiveElement as _, IntoElement, MouseExitEvent,
    ParentElement as _, Pixels, Render, SharedString, Styled as _, Window, canvas, div, relative,
};

use crate::ui::theme::UiTheme;

/// The link under the pointer, in any pane.
#[derive(Default)]
struct Hovered(Option<SharedString>);

impl Global for Hovered {}

/// Records the link the pointer is on, or that it left one, for
/// [`gpuicn`]'s Markdown `on_link_hover`.
pub(crate) fn hover(url: Option<&SharedString>, cx: &mut App) {
    let url = url.cloned();
    if cx
        .try_global::<Hovered>()
        .is_some_and(|hovered| hovered.0 == url)
    {
        return;
    }
    cx.set_global(Hovered(url));
}

/// The link the line shows, for tests.
#[cfg(test)]
pub(crate) fn hovered(cx: &App) -> Option<SharedString> {
    cx.try_global::<Hovered>()
        .and_then(|hovered| hovered.0.clone())
}

/// Clears the line after a pane's transcript scrolled: the link may have
/// gone from under the pointer, or unloaded with its row, and then says
/// nothing more of itself. A link the pointer moves onto after that shows
/// again.
pub(crate) fn scrolled(cx: &mut App) {
    cx.defer(|cx| hover(None, cx));
}

/// A pane's link line, drawn over the line under its composer, which must
/// be positioned. It redraws only when the hovered link changes.
pub(crate) struct LinkStatus {
    /// The transcript's bounds, which the pane measures: the line shows
    /// only for a link in this pane.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    _observe: gpui_kit::Subscription,
}

impl LinkStatus {
    pub(crate) fn new(bounds: Rc<Cell<Bounds<Pixels>>>, cx: &mut Context<Self>) -> Self {
        Self {
            bounds,
            _observe: cx.observe_global::<Hovered>(|_, cx| cx.notify()),
        }
    }
}

impl Render for LinkStatus {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bounds = self.bounds.get();
        let pointer = window.mouse_position();
        let url = cx
            .try_global::<Hovered>()
            .and_then(|hovered| hovered.0.clone())
            // A link in another pane, or one the pointer left the window from.
            .filter(|_| bounds.contains(&pointer));
        let Some(url) = url else {
            return div().absolute().into_any_element();
        };
        let theme = UiTheme::read(cx);
        // The line's own padding and type; the pane's background hides the
        // typing text under it. The right of the line stays clear for what
        // ends it there.
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .max_w(relative(0.7))
            .debug_selector(|| "link-status".into())
            .flex()
            .items_center()
            .px(theme.space(4.))
            .bg(theme.colors.background)
            .text_color(theme.colors.muted_foreground)
            .truncate()
            .child(crate::links::link_destination(&url))
            // The pointer may leave the window from the link without a
            // last move over the text; the line goes with it.
            .child(
                canvas(
                    |_, _, _| {},
                    |_, _, window, _| {
                        window.on_mouse_event(|_: &MouseExitEvent, _, _, cx| hover(None, cx));
                    },
                )
                // Painted only with a size, so it covers the line.
                .absolute()
                .size_full(),
            )
            .into_any_element()
    }
}
