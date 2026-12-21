//! The window's chrome without a title bar (spec
//! `docs/specs/sidebar-and-full-height-window.md` §1, §3): the sidebar and
//! the pane headers are the top edge. The pane that starts the top row draws
//! Toggle sidebar, Back and Forward at the left of its header; the pane that
//! ends it draws the window controls on Windows and client-decorated Linux.
//! Every header drags the window. The main window tells each pane its part
//! with [`PaneChrome`], and the panes draw it with the helpers here.

use gpui_icons::{LucideIcon, lucide};
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, Div, InteractiveElement as _, IntoElement, ParentElement as _, SharedString,
    Styled as _, Window, div, px,
};

use crate::actions::{self, HistoryBack, HistoryForward, ToggleSidebar};
use crate::style::{self, TypeStyleExt as _, ghost_icon, id, link_sm, metrics, muted_icon, scaled};
use crate::ui::{
    button::{Button, ButtonSize, ButtonVariant},
    theme::UiTheme,
    title_bar::{WindowControls, draws_window_controls, window_drag_area},
};

/// A pane header's part in the window's chrome.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PaneChrome {
    /// The first content pane hosts navigation when the sidebar is hidden.
    pub leading: bool,
    /// Put navigation above the title when the two cannot share a row.
    pub stacked: bool,
    /// The user is in a call, which shows here while the sidebar is hidden:
    /// whether there is room for its name or speaker (`calls::pill`).
    pub call_room: Option<bool>,
    pub navigation_width: u16,
    /// Space for macOS controls only when navigation shares their row.
    pub navigation_inset: gpui_kit::Pixels,
    pub folded_split: bool,
    /// History has somewhere to go back or forward to.
    pub back: bool,
    pub forward: bool,
    /// The docked sidebar is hidden; on macOS the header then clears the
    /// traffic lights.
    pub sidebar_hidden: bool,
    /// The header ends the window's top row: the window controls end it.
    pub controls: bool,
    /// The window controls, and the Mentions and Saved buttons beside them,
    /// get a row of their own above the header, so a narrow pane's title,
    /// Expand and Close never compete with them for space.
    pub controls_row: bool,
    /// The header is in the main window, so dragging it moves the window.
    /// Pop-outs keep their own title bar.
    pub drag: bool,
    /// While the sidebar is hidden, what it would show across every team
    /// and server: mentions as a pill on the toggle, else a dot for unread.
    pub hidden_mentions: usize,
    pub hidden_unread: bool,
    /// What the right pane shows, for the pressed state of the Mentions
    /// and Saved buttons that end a leading header and of the channel
    /// header's Pinned and Info buttons.
    pub panel: Option<Panel>,
    /// This header owns the window's Mentions and Saved buttons.
    pub destinations: bool,
}

/// A panel the leading header's buttons open beside a place
/// (`docs/specs/sidebar-places-and-switching.md` §3). Panels never select a
/// sidebar row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Panel {
    Mentions,
    Saved,
    /// The channel's pinned messages, opened from its header.
    Pinned,
    /// The channel's info, opened from its header.
    Info,
    /// The channel's files, opened from its header.
    Files,
}

gpui_kit::actions!(
    matty,
    [
        /// The pointer rests on Toggle sidebar while the sidebar is hidden:
        /// slide it in over the content (spec §3). Not bound to a key.
        PeekSidebar,
        /// The pointer left Toggle sidebar: the peeked sidebar slides out
        /// unless the pointer went to it. Not bound to a key.
        UnpeekSidebar,
    ]
);

/// Exactly one navigation group, anchored to the window even when the
/// sidebar floats. Both hosts use the same inset and button geometry.
pub(crate) fn navigation(chrome: PaneChrome, cx: &App) -> Div {
    let theme = UiTheme::read(cx);
    // Keep the gap draggable, including on Windows where the controls
    // themselves must occlude the caption hitbox.
    let history = exclude_from_drag(div())
        .flex()
        .items_center()
        .gap(px(2.))
        .child(nav_button(
            "chrome.back",
            "Back",
            LucideIcon::ChevronLeft,
            Box::new(HistoryBack),
            chrome.back,
            chrome.sidebar_hidden,
            cx,
        ))
        .child(nav_button(
            "chrome.forward",
            "Forward",
            LucideIcon::ChevronRight,
            Box::new(HistoryForward),
            chrome.forward,
            chrome.sidebar_hidden,
            cx,
        ));
    let row = if chrome.sidebar_hidden {
        div().w(px(f32::from(chrome.navigation_width))).max_w_full()
    } else {
        div().w_full()
    };
    row.flex()
        .flex_shrink_0()
        .items_center()
        .justify_between()
        .pl(chrome.navigation_inset.max(theme.space(2.)))
        .pr(theme.space(2.))
        .child(exclude_from_drag(div()).flex().child(toggle(chrome, cx)))
        .children((!gpui_kit::is_mobile()).then_some(history))
}

/// Recent mentions and Saved messages, for a header that starts the top
/// row: they open their listing beside the current place and show pressed
/// while it is open; pressed, a click closes the right pane (spec §3).
pub fn panels(chrome: PaneChrome, separated: bool, cx: &App) -> Option<AnyElement> {
    use gpui_kit::prelude::FluentBuilder as _;
    if !chrome.destinations {
        return None;
    }
    let theme = UiTheme::read(cx);
    let button = |id: &'static str,
                  label: &'static str,
                  glyph: LucideIcon,
                  panel: Panel,
                  action: Box<dyn gpui_kit::Action>| {
        let pressed = chrome.panel == Some(panel);
        let button = crate::ui::toggle::Toggle::new(id)
            .size(crate::ui::toggle::ToggleSize::Sm)
            .w(scaled(theme, 28.))
            .h(scaled(theme, 28.))
            .aria_label(label)
            .pressed(pressed)
            .px_0()
            .when(pressed, |toggle| toggle.bg(theme.colors.accent))
            .on_change(move |&on, window, cx| {
                if on {
                    window.dispatch_action(action.boxed_clone(), cx)
                } else {
                    window.dispatch_action(Box::new(actions::CloseRightPane), cx)
                }
            })
            .child(crate::style::glyph(
                glyph,
                metrics::ICON,
                if pressed {
                    theme.colors.accent_foreground
                } else {
                    theme.colors.muted_foreground
                },
                theme,
            ));
        style::tipped(
            SharedString::from(format!("{id}.tooltip")),
            actions::tooltip_text(label, label),
            button,
        )
    };
    Some(
        h_flex()
            .flex_shrink_0()
            .gap(px(2.))
            .pr(theme.space(2.))
            .when(separated, |group| {
                group.child(
                    div()
                        .w(style::hairline())
                        .h(scaled(theme, 18.))
                        .mr(theme.space(1.))
                        .bg(theme.colors.border),
                )
            })
            .child(button(
                "chrome.mentions",
                "Recent mentions",
                LucideIcon::AtSign,
                Panel::Mentions,
                Box::new(actions::RecentMentions),
            ))
            .child(button(
                "chrome.saved",
                "Saved messages",
                LucideIcon::Bookmark,
                Panel::Saved,
                Box::new(actions::SavedMessages),
            ))
            .children(downloads(cx))
            .into_any_element(),
    )
}

/// Downloads, after the first file this run: the files downloaded, newest
/// first, as the Mattermost desktop app lists them in its top bar. A saved
/// one opens on a click, and its folder button shows it in its folder.
/// The browser keeps its own list, so Matty on the web has none.
fn downloads(cx: &App) -> Option<AnyElement> {
    use crate::attachments::{FileDownload, RecentDownloads};
    use crate::style::TypeStyleExt as _;
    use gpui_kit::prelude::FluentBuilder as _;
    use gpui_kit::{InteractiveElement as _, StatefulInteractiveElement as _};
    if cfg!(target_family = "wasm") {
        return None;
    }
    let list = RecentDownloads::list(cx);
    if list.is_empty() {
        return None;
    }
    let theme = UiTheme::read(cx).clone();
    let arriving = list
        .iter()
        .any(|(_, _, state)| matches!(state, FileDownload::Downloading { .. }));
    let label = crate::t!("chrome-downloads");
    let tip = label.clone();
    let trigger_theme = theme.clone();
    let popover = crate::ui::popover::popover("chrome.downloads")
        .anchor(gpui_kit::Anchor::TopRight)
        .offset(px(6.))
        .trigger_with(move |open, _, _| {
            let theme = trigger_theme;
            let button = div()
                .id("chrome.downloads.button")
                .centered()
                .w(scaled(&theme, 28.))
                .h(scaled(&theme, 28.))
                .rounded(theme.radius.md)
                .cursor_pointer()
                .when(open, |button| button.bg(theme.colors.accent))
                .hover(|button| button.bg(theme.colors.accent))
                .child(muted_icon(
                    if arriving {
                        LucideIcon::LoaderCircle
                    } else {
                        LucideIcon::Download
                    },
                    metrics::ICON,
                    &theme,
                ));
            style::tipped("chrome.downloads.tooltip", tip.clone(), button).into_any_element()
        })
        .content(move |_, _, cx| {
            let theme = UiTheme::read(cx).clone();
            let rows = list.into_iter().map(|(id, name, state)| {
                let meta = match &state {
                    FileDownload::Downloading { received, total } => match total {
                        Some(total) if *total > 0 => crate::t!(
                            "attachments-downloading-percent",
                            percent = (received.saturating_mul(100) / total).min(100)
                        ),
                        _ => crate::t!(
                            "attachments-downloading-size",
                            size = crate::attachments::format_size(*received)
                        ),
                    },
                    FileDownload::Saved(path) => path
                        .parent()
                        .map(|folder| {
                            let shown = dirs::home_dir()
                                .and_then(|home| folder.strip_prefix(home).ok())
                                .map(|rest| format!("~/{}", rest.display()))
                                .unwrap_or_else(|| folder.display().to_string());
                            crate::t!("chrome-downloads-saved", folder = shown)
                        })
                        .unwrap_or_default(),
                    FileDownload::Failed => crate::t!("chrome-downloads-failed"),
                };
                let saved = match &state {
                    FileDownload::Saved(path) => Some(path.clone()),
                    _ => None,
                };
                let open_path = saved.clone();
                style::row(&theme, 2.5)
                    .id(id!("chrome.downloads.{id}"))
                    .px(theme.space(2.))
                    .py(theme.space(1.5))
                    .rounded(theme.radius.md)
                    .when(saved.is_some(), |row| {
                        row.cursor_pointer()
                            .hover(|row| row.bg(theme.colors.accent))
                            .on_click(move |_, _, cx| {
                                if let Some(path) = &open_path {
                                    crate::main_window::open_download(path, cx);
                                }
                            })
                    })
                    .child(
                        lucide(state.icon(&name))
                            .size(scaled(&theme, metrics::ICON))
                            .flex_shrink_0()
                            .text_color(match state {
                                FileDownload::Failed => theme.colors.destructive,
                                _ => theme.colors.muted_foreground,
                            }),
                    )
                    .child(
                        v_flex()
                            .fill_w()
                            .child(
                                div()
                                    .truncate()
                                    .text(style::UI_STRONG, theme.colors.popover_foreground, &theme)
                                    .child(name.clone()),
                            )
                            .child(div().truncate().muted(&theme).child(meta)),
                    )
                    .children(saved.map(|path| {
                        let label = crate::t!("chrome-downloads-show", name = name.to_string());
                        style::tipped(
                            SharedString::from(format!("chrome.downloads.{id}.show.tip")),
                            crate::t!("chrome-downloads-show-tip"),
                            ghost_icon(id!("chrome.downloads.{id}.show"), label)
                                .on_click(move |_, _, cx| {
                                    cx.stop_propagation();
                                    cx.reveal_path(&path);
                                })
                                .child(muted_icon(
                                    LucideIcon::FolderOpen,
                                    metrics::ICON_SMALL,
                                    &theme,
                                )),
                        )
                    }))
            });
            crate::ui::popover::popover_popup("chrome.downloads.popup", label.clone(), cx)
                .w(scaled(&theme, 320.))
                .gap(theme.space(1.))
                .child(
                    h_flex()
                        .justify_between()
                        .px(theme.space(2.))
                        .child(crate::ui::popover::popover_title(cx).child(label.clone()))
                        .child(
                            link_sm(
                                "chrome.downloads.clear",
                                crate::t!("chrome-downloads-clear"),
                            )
                            .on_click(|_, window, cx| {
                                RecentDownloads::clear(cx);
                                window.refresh();
                            }),
                        ),
                )
                .child(
                    v_flex()
                        .id("chrome.downloads.list")
                        .max_h(scaled(&theme, 360.))
                        .overflow_y_scroll()
                        .children(rows),
                )
        });
    Some(popover.into_any_element())
}

/// The window controls, for a header that ends the top row; `None` where
/// the platform draws its own.
pub fn trailing(chrome: PaneChrome, window: &Window) -> Option<AnyElement> {
    (chrome.controls && draws_window_controls(window)).then(|| {
        div()
            .h_full()
            .flex()
            .flex_shrink_0()
            .debug_selector(|| "window-controls".into())
            .child(WindowControls::new().h_full())
            .into_any_element()
    })
}

/// Whether the header ends in window controls, so its own right padding
/// goes and the controls sit flush with the window's edge.
pub fn has_controls(chrome: PaneChrome, window: &Window) -> bool {
    chrome.controls && draws_window_controls(window)
}

/// The window's frame where Matty decorates it itself (Linux under client-
/// side decorations): the shadow, the border, and the band along each edge
/// that resizes the window, kept clear of the content so a press there never
/// lands on a header and drags or clicks it. Elsewhere `content` fills the
/// window as it is.
pub fn window_frame(content: impl IntoElement) -> impl IntoElement {
    gpui_kit::component::window_border().child(content)
}

/// How wide the content inside [`window_frame`] is: the window less the
/// shadow and the 1px border on each side not tiled against the screen edge.
pub fn content_width(window: &Window) -> gpui_kit::Pixels {
    let paddings = gpui_kit::component::window_paddings(window);
    let border = match window.window_decorations() {
        gpui_kit::Decorations::Client { tiling } => {
            px(f32::from(u8::from(!tiling.left) + u8::from(!tiling.right)))
        }
        gpui_kit::Decorations::Server => px(0.),
    };
    window.viewport_size().width - paddings.left - paddings.right - border
}

/// Keeps a group of controls out of its parent's native drag hitbox.
///
/// On Windows GPUI checks the parent's caption hitbox before the child's
/// window-control hitbox. Occluding the caption behind the controls lets
/// native caption buttons and ordinary client clicks reach their targets.
pub(crate) fn exclude_from_drag(group: Div) -> Div {
    if cfg!(windows) {
        group.occlude()
    } else {
        group
    }
}

/// Makes a header drag the window when it is in the main window.
pub fn drag<E>(
    id: impl Into<gpui_kit::ElementId>,
    header: E,
    chrome: PaneChrome,
    window: &mut Window,
    cx: &mut App,
) -> E
where
    E: gpui_kit::StatefulInteractiveElement + gpui_kit::base::InteractiveElementExt + IntoElement,
{
    if chrome.drag {
        window_drag_area(id, header, window, cx)
    } else {
        header
    }
}

/// Toggle sidebar; while the sidebar is hidden it carries what waits there
/// and resting on it peeks the sidebar.
fn toggle(chrome: PaneChrome, cx: &App) -> impl IntoElement {
    use gpui_kit::prelude::FluentBuilder as _;
    use gpui_kit::{InteractiveElement as _, StatefulInteractiveElement as _};
    let theme = UiTheme::read(cx);
    let ring = theme.colors.background;
    let mark = if !chrome.sidebar_hidden {
        None
    } else if chrome.hidden_mentions > 0 {
        Some(
            crate::ui::badge::Badge::count(chrome.hidden_mentions, 99)
                .h(scaled(theme, 15.))
                .min_w(scaled(theme, 15.))
                .px(px(3.))
                .text_size(theme.text(9.5))
                .line_height(theme.text(9.5))
                .bg(theme.colors.primary)
                .text_color(theme.colors.primary_foreground)
                .border_2()
                .border_color(ring)
                .absolute()
                // Past the icon's corner, so the count never covers it (#2161).
                .top(px(-5.))
                .right(px(-9.))
                .into_any_element(),
        )
    } else if chrome.hidden_unread {
        Some(
            div()
                .absolute()
                .top(px(1.))
                .right(px(1.))
                .size(scaled(theme, 9.))
                .rounded_full()
                .bg(theme.colors.foreground)
                .border_2()
                .border_color(ring)
                .into_any_element(),
        )
    } else {
        None
    };
    let hidden = chrome.sidebar_hidden;
    let back = hidden && gpui_kit::is_mobile();
    div()
        .id("chrome.sidebar.peek")
        .relative()
        // A phone has no pointer to peek with.
        .when(hidden && !gpui_kit::is_mobile(), |el| {
            el.on_hover(|hovered, window, cx| {
                if *hovered {
                    window.dispatch_action(Box::new(PeekSidebar), cx);
                } else {
                    window.dispatch_action(Box::new(UnpeekSidebar), cx);
                }
            })
        })
        // On a phone the sidebar is the page under the channel: back to it.
        .child(nav_button(
            "chrome.sidebar",
            if back { "Back" } else { "Toggle sidebar" },
            if back {
                LucideIcon::ChevronLeft
            } else {
                LucideIcon::PanelLeft
            },
            Box::new(ToggleSidebar),
            true,
            hidden,
            cx,
        ))
        .children(mark)
}

/// A 28px ghost icon button that dispatches `action`, with a tooltip
/// naming it and its shortcut (spec §3).
fn nav_button(
    id: &'static str,
    label: &'static str,
    glyph: LucideIcon,
    action: Box<dyn gpui_kit::Action>,
    enabled: bool,
    on_page: bool,
    cx: &App,
) -> impl IntoElement {
    let theme = UiTheme::read(cx);
    let button = Button::new(id)
        .variant(if on_page {
            ButtonVariant::Ghost
        } else {
            ButtonVariant::Sidebar
        })
        .size(ButtonSize::IconSm)
        .w(scaled(theme, 28.))
        .h(scaled(theme, 28.))
        .aria_label(label)
        .disabled(!enabled)
        .on_click(move |_, window, cx| window.dispatch_action(action.boxed_clone(), cx))
        .child(crate::style::glyph(
            glyph,
            metrics::ICON,
            if on_page {
                theme.colors.muted_foreground
            } else {
                theme.colors.sidebar_muted_foreground()
            },
            theme,
        ));
    style::tipped(
        SharedString::from(format!("{id}.tooltip")),
        actions::tooltip_text(label, label),
        button,
    )
}

/// `header` as the window's top edge: the leading group before it and the
/// window controls after it when this pane has them, the whole row
/// dragging the window. Each part carries the header's hairline, so the
/// line under the row stays whole.
pub fn frame(
    id: &'static str,
    chrome: PaneChrome,
    header: impl IntoElement,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    frame_inner(id, chrome, header.into_any_element(), false, window, cx)
}

pub(crate) fn conversation_frame(
    chrome: PaneChrome,
    header: impl IntoElement,
    compact: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    frame_inner(
        "channel.header",
        chrome,
        header.into_any_element(),
        compact,
        window,
        cx,
    )
}

fn frame_inner(
    id: &'static str,
    chrome: PaneChrome,
    header: AnyElement,
    compact: bool,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    let theme = UiTheme::read(cx).clone();
    let edge = |part: gpui_kit::Div| {
        part.flex_shrink_0()
            .h(scaled(&theme, metrics::HEADER_HEIGHT))
            .flex()
            .items_center()
            .border_b(style::hairline())
            .border_color(theme.colors.border)
    };
    let stacked = (!compact && chrome.leading && chrome.sidebar_hidden && chrome.stacked)
        || (chrome.controls_row && has_controls(chrome, window));
    let leading = (chrome.leading && chrome.sidebar_hidden).then(|| {
        edge(div()).flex_shrink(1.).min_w_0().child(if compact {
            exclude_from_drag(div())
                .flex()
                .pl(chrome.navigation_inset.max(theme.space(2.)))
                .child(toggle(chrome, cx))
        } else {
            navigation(chrome, cx)
        })
    });
    // Keep the destinations at the window edge, outside Expand and Close,
    // at every width: a narrow header truncates its title first (#2162).
    // A phone keeps them in the channel's menu.
    let panels = if compact && gpui_kit::is_mobile() {
        chrome.destinations.then(|| downloads(cx)).flatten()
    } else if compact {
        panels(chrome, false, cx)
    } else {
        let separated = !stacked && matches!(id, "channel.header" | "pane.header");
        panels(chrome, separated, cx)
    }
    .map(|group| edge(exclude_from_drag(div())).child(group));
    // The sidebar has the call's bar; without it the call is here, drawn by
    // the window.
    let call = chrome
        .call_room
        .filter(|_| chrome.leading && chrome.sidebar_hidden)
        .and_then(|_| crate::calls::pill_room(cx))
        .map(|call| edge(exclude_from_drag(div())).child(call));
    let trailing =
        trailing(chrome, window).map(|controls| edge(exclude_from_drag(div())).child(controls));
    if leading.is_none() && panels.is_none() && trailing.is_none() && !chrome.drag {
        return header;
    }
    let mut title = Some(header);
    let middle = if stacked {
        edge(div()).flex_1()
    } else {
        div().fill_w().children(title.take())
    };
    let row = gpui_kit::InteractiveElement::id(div(), id)
        .flex()
        .flex_shrink_0()
        .w_full()
        .min_w_0()
        .children(leading)
        .child(middle)
        .children(call)
        .children(panels)
        .children(trailing);
    let row = drag(id!("{id}.drag"), row, chrome, window, cx);
    match title {
        Some(title) => div().flex_none().child(row).child(title).into_any_element(),
        None => row.into_any_element(),
    }
}
