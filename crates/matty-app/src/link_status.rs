//! Where the link under the pointer goes, shown at the bottom-left as
//! browsers show it, rather than in a tooltip that follows the pointer: on
//! the line under the composer of the pane the link is in, over the
//! "is typing" text while a link is hovered. A link anywhere else (a
//! dialog's preview, a pane without a composer) keeps its tooltip.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use gpui_kit::{
    AnyView, App, AppContext as _, Context, Entity, Global, Hitbox, HitboxBehavior,
    InteractiveElement as _, IntoElement, MouseExitEvent, MouseMoveEvent, ParentElement as _,
    Pixels, Render, SharedString, Styled as _, Window, WindowId, canvas, div, relative,
};

use crate::style::{metrics, scaled};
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

/// The transcript a pane's line speaks for, as last drawn: a link under
/// the pointer there shows on the line.
#[derive(Default)]
struct Area(RefCell<Option<Hitbox>>);

impl Area {
    /// Whether the pointer is on the transcript, with nothing drawn over
    /// it there, such as a dialog.
    fn hovered(&self, window: &Window) -> bool {
        self.0
            .borrow()
            .as_ref()
            .is_some_and(|hitbox| hitbox.is_hovered(window))
    }
}

/// Each window's transcripts with a line.
#[derive(Default)]
struct Areas(HashMap<WindowId, Vec<Weak<Area>>>);

impl Global for Areas {}

/// Whether a link under the pointer in `window` shows on a pane's line,
/// so it needs no tooltip.
pub(crate) fn on_a_line(window: &Window, cx: &App) -> bool {
    cx.try_global::<Areas>()
        .and_then(|areas| areas.0.get(&window.window_handle().window_id()))
        .is_some_and(|areas| {
            areas
                .iter()
                .filter_map(Weak::upgrade)
                .any(|area| area.hovered(window))
        })
}

/// A link's tooltip, where no line shows where it goes; nothing where
/// one does.
pub(crate) fn link_tooltip(url: &SharedString, window: &Window, cx: &mut App) -> AnyView {
    if on_a_line(window, cx) {
        return cx.new(|_| NoTooltip).into();
    }
    crate::ui::tooltip::text_tooltip(crate::links::link_destination(url), cx)
}

struct NoTooltip;

impl Render for NoTooltip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

/// A pane's link line, drawn over the line under its composer, which must
/// be positioned. It redraws only when the hovered link changes.
///
/// The line goes once the pointer is off every transcript of its window,
/// whatever tells: a move elsewhere, a mouse exit where the platform sends
/// one, the window losing the pointer (on Windows, GPUI's only sign that
/// it left), or the window going to the background.
pub(crate) struct LinkStatus {
    /// The pane's transcript: the line shows only for a link there.
    area: Rc<Area>,
    /// The window the pane is in, whose hovered link the line shows.
    window: WindowId,
    /// Whether the pointer was in the window at the last render, to tell
    /// when it leaves.
    pointer_in: Cell<bool>,
    _observe: gpui_kit::Subscription,
    _activation: gpui_kit::Subscription,
    _release: gpui_kit::Subscription,
}

impl LinkStatus {
    pub(crate) fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let activation = cx.observe_window_activation(window, |this, window, cx| {
            if !window.is_window_active() {
                set(this.window, None, cx);
            }
        });
        let window = window.window_handle().window_id();
        let area = Rc::new(Area::default());
        cx.default_global::<Areas>()
            .0
            .entry(window)
            .or_default()
            .push(Rc::downgrade(&area));
        Self {
            area,
            window,
            pointer_in: Cell::new(false),
            _observe: cx.observe_global::<Hovered>(|_, cx| cx.notify()),
            _activation: activation,
            // A closed pop-out's link, and its transcripts, go with it.
            _release: cx.on_release(move |this, cx| {
                set(window, None, cx);
                let areas = &mut cx.default_global::<Areas>().0;
                if let Some(list) = areas.get_mut(&window) {
                    list.retain(|area| {
                        area.upgrade()
                            .is_some_and(|area| !Rc::ptr_eq(&area, &this.area))
                    });
                    if list.is_empty() {
                        areas.remove(&window);
                    }
                }
            }),
        }
    }

    /// Marks the transcript the line speaks for: a child of it, which must
    /// be positioned, drawn before its content.
    pub(crate) fn area(&self) -> impl IntoElement + use<> {
        let area = self.area.clone();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                *area.0.borrow_mut() = Some(hitbox);
                // A move off every transcript, out of the window included,
                // ends the link, though the link's text sees no last move.
                window.on_mouse_event(|_: &MouseMoveEvent, phase, window, cx| {
                    if phase.bubble() && !on_a_line(window, cx) {
                        hover(None, window, cx);
                    }
                });
            },
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }
}

/// Places a pane's link line over a line under its composer, which must
/// be positioned: over the typing text, which starts `inset` from the
/// line's left edge, and the line's first [`metrics::TYPING_LINE`], above
/// any room the line leaves under it.
pub(crate) fn over_line(status: &Entity<LinkStatus>, inset: Pixels, cx: &App) -> impl IntoElement {
    div()
        .absolute()
        .top_0()
        .left(inset)
        .right(inset)
        .h(scaled(UiTheme::read(cx), metrics::TYPING_LINE))
        .child(status.clone())
}

impl Render for LinkStatus {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // The pointer left the window: GPUI redraws it then, with no mouse
        // exit on Windows, and still hit-tests where the pointer was.
        let pointer_in = window.is_window_hovered();
        if self.pointer_in.replace(pointer_in) && !pointer_in {
            let id = self.window;
            cx.defer(move |cx| set(id, None, cx));
            return div().absolute().into_any_element();
        }
        let url = cx
            .try_global::<Hovered>()
            .and_then(|hovered| hovered.0.get(&self.window).cloned())
            // A link in another pane, over the transcript (a dialog's), or
            // one the pointer left the window from.
            .filter(|_| self.area.hovered(window));
        let Some(url) = url else {
            return div().absolute().into_any_element();
        };
        let theme = UiTheme::read(cx);
        // From where the typing text starts ([`over_line`]), in the line's
        // type; the pane's background hides the typing text under it. The
        // right of the line stays clear for what ends it there.
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .max_w(relative(0.7))
            .debug_selector(|| "link-status".into())
            .flex()
            .items_center()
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
    use gpui_kit::{
        AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render, Styled as _,
        VisualTestContext, Window, WindowHandle, div, point, px,
    };

    use super::LinkStatus;

    /// A pane with its link line over the whole window.
    struct Pane {
        status: Entity<LinkStatus>,
    }

    impl Render for Pane {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .relative()
                .child(self.status.read(cx).area())
                .child(self.status.clone())
        }
    }

    fn pane(cx: &mut gpui_kit::TestAppContext) -> WindowHandle<Pane> {
        cx.add_window(move |window, cx| Pane {
            status: cx.new(|cx| LinkStatus::new(window, cx)),
        })
    }

    /// Whether `window` shows a link line, with the pointer on it.
    fn shows(window: WindowHandle<Pane>, cx: &mut gpui_kit::TestAppContext) -> bool {
        let cx = &mut VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| window.draw(cx).clear(cx));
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

    /// The line goes once the pointer leaves the window, though no mouse
    /// exit comes (Windows sends none): on a move outside the window, and
    /// when the window goes to the background.
    #[gpui_kit::test]
    fn the_line_goes_without_a_mouse_exit(cx: &mut gpui_kit::TestAppContext) {
        cx.update(crate::ui::theme::init);
        let a = pane(cx);
        let link = |cx: &mut gpui_kit::TestAppContext| {
            a.update(cx, |_, window, cx| {
                window.activate_window();
                super::hover(Some(&"https://example.com/a".into()), window, cx)
            })
            .unwrap();
        };
        link(cx);
        assert!(shows(a, cx));
        let cx = &mut VisualTestContext::from_window(a.into(), cx);
        cx.simulate_mouse_move(point(px(-40.), px(-40.)), None, Default::default());
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            cx.debug_bounds("link-status").is_none(),
            "a move out of the window"
        );
        assert!(cx.update(|window, cx| super::hovered(window, cx)).is_none());

        cx.update(|window, cx| {
            window.activate_window();
            super::hover(Some(&"https://example.com/a".into()), window, cx)
        });
        cx.simulate_mouse_move(point(px(20.), px(20.)), None, Default::default());
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("link-status").is_some(), "back on the link");
        cx.deactivate_window();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(
            cx.debug_bounds("link-status").is_none(),
            "the window went behind"
        );
        assert!(cx.update(|window, cx| super::hovered(window, cx)).is_none());
    }
}
