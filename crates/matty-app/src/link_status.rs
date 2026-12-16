//! Where the link under the pointer goes, shown at the bottom-left as
//! browsers show it, rather than in a tooltip that follows the pointer: on
//! the line under the composer of the pane the link is in, over the
//! "is typing" text while a link is hovered.

use std::cell::Cell;
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{
    App, Bounds, Context, Entity, Global, InteractiveElement as _, IntoElement, MouseExitEvent,
    ParentElement as _, Pixels, Render, SharedString, Styled as _, Window, WindowId, canvas, div,
    relative,
};

use crate::ui::theme::UiTheme;

/// The link under the pointer in each window, in any of its panes. A
/// window shows and clears only its own.
#[derive(Default)]
struct Hovered(HashMap<WindowId, SharedString>);

impl Global for Hovered {}

/// Records the link the pointer is on in `window`, or that it left one,
/// for [`gpuicn`]'s Markdown `on_link_hover`.
pub(crate) fn hover(url: Option<&SharedString>, window: &Window, cx: &mut App) {
    set(window.window_handle().window_id(), url.cloned(), cx);
}

fn set(window: WindowId, url: Option<SharedString>, cx: &mut App) {
    let current = cx
        .try_global::<Hovered>()
        .and_then(|hovered| hovered.0.get(&window));
    if current == url.as_ref() {
        return;
    }
    let hovered = &mut cx.default_global::<Hovered>().0;
    match url {
        Some(url) => hovered.insert(window, url),
        None => hovered.remove(&window),
    };
}

/// The link `window`'s line shows, for tests.
#[cfg(test)]
pub(crate) fn hovered(window: &Window, cx: &App) -> Option<SharedString> {
    cx.try_global::<Hovered>()
        .and_then(|hovered| hovered.0.get(&window.window_handle().window_id()).cloned())
}

/// Clears the line in `status`'s window, when what its pane showed went.
pub(crate) fn clear(status: &Entity<LinkStatus>, cx: &mut App) {
    let window = status.read(cx).window;
    set(window, None, cx);
}

/// Clears the line after `status`'s pane scrolled: the link may have gone
/// from under the pointer, or unloaded with its row, and then says nothing
/// more of itself. A link the pointer moves onto after that shows again.
pub(crate) fn scrolled(status: &Entity<LinkStatus>, cx: &mut App) {
    let window = status.read(cx).window;
    cx.defer(move |cx| set(window, None, cx));
}

/// A pane's link line, drawn over the line under its composer, which must
/// be positioned. It redraws only when the hovered link changes.
pub(crate) struct LinkStatus {
    /// The transcript's bounds, which the pane measures: the line shows
    /// only for a link in this pane.
    bounds: Rc<Cell<Bounds<Pixels>>>,
    /// The window the pane is in, whose hovered link the line shows.
    window: WindowId,
    _observe: gpui_kit::Subscription,
    _release: gpui_kit::Subscription,
}

impl LinkStatus {
    pub(crate) fn new(
        bounds: Rc<Cell<Bounds<Pixels>>>,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let window = window.window_handle().window_id();
        Self {
            bounds,
            window,
            _observe: cx.observe_global::<Hovered>(|_, cx| cx.notify()),
            // A closed pop-out's link goes with it.
            _release: cx.on_release(move |_, cx| set(window, None, cx)),
        }
    }
}

impl Render for LinkStatus {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let bounds = self.bounds.get();
        let pointer = window.mouse_position();
        let url = cx
            .try_global::<Hovered>()
            .and_then(|hovered| hovered.0.get(&self.window).cloned())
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
                        window.on_mouse_event(|_: &MouseExitEvent, _, window, cx| {
                            hover(None, window, cx)
                        });
                    },
                )
                // Painted only with a size, so it covers the line.
                .absolute()
                .size_full(),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit::{
        AppContext as _, Bounds, Context, Entity, IntoElement, ParentElement as _, Render,
        Styled as _, VisualTestContext, Window, WindowHandle, div, point, px, size,
    };

    use super::LinkStatus;

    /// A pane with its link line over the whole window.
    struct Pane {
        status: Entity<LinkStatus>,
    }

    impl Render for Pane {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().relative().child(self.status.clone())
        }
    }

    fn pane(cx: &mut gpui_kit::TestAppContext) -> WindowHandle<Pane> {
        let bounds = Rc::new(Cell::new(Bounds::new(
            point(px(0.), px(0.)),
            size(px(2000.), px(2000.)),
        )));
        cx.add_window(move |window, cx| Pane {
            status: cx.new(|cx| LinkStatus::new(bounds, window, cx)),
        })
    }

    /// Whether `window` shows a link line, with the pointer on it.
    fn shows(window: WindowHandle<Pane>, cx: &mut gpui_kit::TestAppContext) -> bool {
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        cx.simulate_mouse_move(point(px(20.), px(20.)), None, Default::default());
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.debug_bounds("link-status").is_some()
    }

    /// A link hovered in one window shows only there: another pop-out
    /// neither shows it nor clears it, and it goes when its window closes.
    #[gpui_kit::test]
    fn a_hovered_link_stays_in_its_window(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::ui::theme::init);
        let (a, b) = (pane(cx), pane(cx));
        a.update(cx, |_, window, cx| {
            super::hover(Some(&"https://example.com/a".into()), window, cx)
        })
        .unwrap();
        assert!(shows(a, cx), "its own window shows it");
        assert!(!shows(b, cx), "another does not");
        let other = b.update(cx, |pane, _, _| pane.status.clone()).unwrap();
        cx.update(|cx| super::clear(&other, cx));
        cx.update(|cx| super::scrolled(&other, cx));
        cx.run_until_parked();
        assert!(shows(a, cx), "another window's clearing leaves it");
        a.update(cx, |_, window, _| window.remove_window()).unwrap();
        cx.run_until_parked();
        assert!(
            cx.update(|cx| cx
                .try_global::<super::Hovered>()
                .is_none_or(|h| h.0.is_empty())),
            "it went with its window"
        );
    }
}
