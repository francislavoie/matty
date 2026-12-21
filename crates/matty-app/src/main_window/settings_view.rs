//! Settings (#732, docs/specs/settings-window-and-team-switcher.md §1): a
//! modal panel over the main window, as in Mattermost, with the section
//! list and a search field on the left and the chosen section's page on the
//! right. The pages are the main window's (`settings_pages.rs`); this view
//! only hosts and lays them out, so every change applies to the window at
//! once. Being part of the window, it stays in front of it while its
//! toasts are used, and the window's own toasts show over it.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gpui_icons::LucideIcon;
use gpui_kit::base::{h_flex, v_flex};
use gpui_kit::{
    AnyElement, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable,
    InteractiveElement as _, IntoElement, ParentElement as _, Pixels, Render, ScrollHandle,
    SharedString, Size, Styled as _, Subscription, WeakEntity, Window, div, size,
};

use super::MainWindow;
use super::settings_pages::{Section, section_list};
use crate::actions::{self, CloseWindow, FocusSearch};
use crate::fields::TextEntity as _;
use crate::later::Later as _;
use crate::settings::{SettingsChanged, SettingsStore};
use crate::style::{self, TypeStyleExt as _, col, glyph, metrics, muted_icon, row, scaled};
use crate::t;
use crate::ui::{
    button::{Button, ButtonSize, ButtonVariant},
    dialog::{DialogHandle, dialog_close, dialog_popup, dialog_title, dialog_with},
    input::{Input, InputEvent, InputState},
    input_group::{InputGroup, InputGroupAddon},
    menu::MenuState,
    scroll_area::ScrollArea,
    select::{SelectEvent, SelectItem, SelectState},
    theme::{UiTheme, primitives::dismiss},
    toast::ToastState,
};

/// The panel's largest size, in px at zoom 1. A smaller window gets a
/// smaller panel, inside a margin.
const MAX_SIZE: (f32, f32) = (1040., 760.);
/// The section list's width, in px at zoom 1.
pub(super) const SECTION_LIST_WIDTH: f32 = 212.;
/// The narrowest page shown beside the section list; a narrower panel puts
/// the list behind a menu button.
const PAGE_MIN_WIDTH: f32 = 440.;

/// The panel's size in a window `viewport` big: [`MAX_SIZE`], or less to
/// keep a margin around it.
fn panel_size(viewport: Size<Pixels>, theme: &UiTheme) -> Size<Pixels> {
    let margin = theme.space(6.) * 2.;
    size(
        scaled(theme, MAX_SIZE.0).min(viewport.width - margin),
        scaled(theme, MAX_SIZE.1).min(viewport.height - margin),
    )
}

/// What the main window keeps of Settings.
pub(super) struct SettingsHost {
    /// The open Settings.
    pub(super) view: Option<Entity<SettingsView>>,
    /// Opens and closes the panel; Esc, its close button and a click beside
    /// it close it.
    pub(super) dialog: DialogHandle,
    /// Settings just opened: focus goes into it once it draws.
    focus_view: bool,
}

impl Default for SettingsHost {
    fn default() -> Self {
        Self {
            view: None,
            dialog: DialogHandle::new(false),
            focus_view: false,
        }
    }
}

/// What a page select does with the value picked.
type OnChange = Rc<dyn Fn(&str, &mut MainWindow, &mut Context<MainWindow>)>;

/// The cards whose "More options" is open, by id, while Settings is open.
pub(super) type OpenFolds = Rc<RefCell<HashSet<SharedString>>>;
/// Told where the row Settings goes to was drawn, to scroll to it.
pub(super) type Arrive = Rc<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;
/// Shows a card or a row, by id, on its page.
pub(super) type GoTo = Rc<dyn Fn(Section, SharedString, &mut Window, &mut App)>;

/// How long the page keeps scrolling to a row it goes to: until "More
/// options" has opened over it.
const ARRIVE: Duration = Duration::from_millis(400);

/// One select on a settings page, kept while Settings is open: a select
/// owns its popup state, so it cannot be rebuilt each frame. `on_change`
/// is the page's latest handler.
pub(super) struct PageSelect {
    pub(super) state: Entity<SelectState>,
    on_change: Rc<std::cell::RefCell<OnChange>>,
    _subscription: Subscription,
}

/// A saved server's place when its menu was built: index, count, shown,
/// paused (#1661), and the style chosen for it (#1694).
pub(super) type MenuPlace = (usize, usize, bool, bool, Option<String>);

/// A rename dialog's field, filled with the name as it opens.
#[derive(Default)]
pub(super) struct NameField {
    pub(super) input: Option<(Entity<InputState>, Subscription)>,
    pub(super) filled: bool,
    /// Shows dots for what is typed.
    pub(super) masked: bool,
}

impl NameField {
    pub(super) fn masked() -> Self {
        Self {
            masked: true,
            ..Self::default()
        }
    }
}

/// What the pages keep while Settings is open: the selects drawn, by id,
/// and the confirmations Advanced opens.
pub(super) struct PageSelects {
    selects: HashMap<SharedString, PageSelect>,
    pub(super) folds: OpenFolds,
    /// The card or row the page goes to, by id, and what scrolls there.
    pub(super) goto: Option<SharedString>,
    pub(super) arrive: Option<Arrive>,
    /// What a search result's heading does.
    pub(super) go: Option<GoTo>,
    pub(super) clear_cache: DialogHandle,
    pub(super) reset_all: DialogHandle,
    /// "Remove {server}?" and "Sign out of {server}?", for the saved
    /// server in `server_action`.
    pub(super) remove_server: DialogHandle,
    pub(super) sign_out: DialogHandle,
    pub(super) server_action: Rc<std::cell::Cell<Option<usize>>>,
    /// "Rename {server}", with its name field.
    pub(super) rename_server: DialogHandle,
    pub(super) server_name: NameField,
    /// The authentication secret of the server in `server_action`.
    pub(super) server_secret: DialogHandle,
    pub(super) secret_field: NameField,
    /// Each saved server's ⋯ menu, by its key, with what its items were
    /// built for.
    pub(super) server_menus: HashMap<SharedString, (Entity<MenuState>, MenuPlace)>,
    /// "Leave {team}?" for the team in `team_action` (id, name), and each
    /// team's ⋯ menu, by id (#745).
    pub(super) leave_team: DialogHandle,
    pub(super) team_action: Rc<std::cell::RefCell<Option<(SharedString, SharedString)>>>,
    pub(super) team_menus: HashMap<SharedString, Entity<MenuState>>,
    /// The saved style a ⋯ menu acts on, "Rename…" with its name field,
    /// and "Delete…".
    pub(super) style_target: Rc<std::cell::RefCell<Option<String>>>,
    pub(super) rename_style: DialogHandle,
    pub(super) delete_style: DialogHandle,
    pub(super) style_name: NameField,
    /// Each saved style's ⋯ menu, by name.
    pub(super) style_menus: HashMap<String, Entity<MenuState>>,
    /// Appearance's Share ▾ menu.
    pub(super) share_menu: Option<Entity<MenuState>>,
    /// The accent's hex field (#855), and the color it was last filled
    /// with, so a color picked elsewhere shows in it.
    pub(super) accent_hex: Option<(Entity<InputState>, Subscription)>,
    pub(super) accent_hex_shown: Option<String>,
}

impl Default for PageSelects {
    fn default() -> Self {
        Self {
            selects: HashMap::new(),
            folds: OpenFolds::default(),
            goto: None,
            arrive: None,
            go: None,
            clear_cache: DialogHandle::new(false),
            reset_all: DialogHandle::new(false),
            remove_server: DialogHandle::new(false),
            sign_out: DialogHandle::new(false),
            server_action: Rc::default(),
            rename_server: DialogHandle::new(false),
            server_name: NameField::default(),
            server_secret: DialogHandle::new(false),
            secret_field: NameField::masked(),
            server_menus: HashMap::new(),
            leave_team: DialogHandle::new(false),
            team_action: Rc::default(),
            team_menus: HashMap::new(),
            style_target: Rc::default(),
            rename_style: DialogHandle::new(false),
            delete_style: DialogHandle::new(false),
            style_name: NameField::default(),
            style_menus: HashMap::new(),
            share_menu: None,
            accent_hex: None,
            accent_hex_shown: None,
        }
    }
}

impl PageSelects {
    /// The select `id` with `options` (value, label), showing `value`;
    /// picking an option calls `on_change` with its value. Created on first
    /// use in this window; later calls update its value and handler.
    pub(super) fn get(
        &mut self,
        id: impl Into<SharedString>,
        options: &[(&'static str, SharedString)],
        value: &str,
        on_change: impl Fn(&str, &mut MainWindow, &mut Context<MainWindow>) + 'static,
        window: &mut Window,
        cx: &mut Context<MainWindow>,
    ) -> Entity<SelectState> {
        let id = id.into();
        super::settings_pages::note_options(&id, options);
        let on_change: OnChange = Rc::new(on_change);
        let entry = self.selects.entry(id).or_insert_with(|| {
            let items: Vec<SelectItem> = options
                .iter()
                .map(|(value, label)| SelectItem::new(*value, label.clone()))
                .collect();
            let state = cx.new(|cx| SelectState::new(items, window, cx));
            let handler = Rc::new(std::cell::RefCell::new(on_change.clone()));
            let changed = handler.clone();
            let subscription = cx.subscribe(&state, move |this, _, event: &SelectEvent, cx| {
                if let SelectEvent::Change(Some(value)) = event {
                    let handler = changed.borrow().clone();
                    handler(value, this, cx);
                }
            });
            PageSelect {
                state,
                on_change: handler,
                _subscription: subscription,
            }
        });
        *entry.on_change.borrow_mut() = on_change;
        let value = SharedString::from(value.to_owned());
        if entry.state.read(cx).value() != Some(&value) {
            entry
                .state
                .update(cx, |state, cx| state.set_value(Some(value), window, cx));
        }
        entry.state.clone()
    }
}

/// Settings: the section list and search on the left, a page on the right.
pub(crate) struct SettingsView {
    main: WeakEntity<MainWindow>,
    section: Section,
    sections_open: bool,
    search: Entity<InputState>,
    focus: FocusHandle,
    pub(super) selects: PageSelects,
    /// Where each page is scrolled to.
    scrolls: [ScrollHandle; Section::ALL.len()],
    _subscriptions: Vec<Subscription>,
}

impl SettingsView {
    fn new(
        main: &Entity<MainWindow>,
        toasts: WeakEntity<ToastState>,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(t!("settings-search")));
        let subscriptions = vec![
            // A setting changed here or anywhere else redraws the page.
            cx.observe(main, |_, _, cx| cx.notify()),
            cx.subscribe(
                &SettingsStore::global(cx),
                |_, _, _: &SettingsChanged, cx| cx.notify(),
            ),
            cx.subscribe_in(&search, window, |this, _, event: &InputEvent, _, cx| {
                if matches!(event, InputEvent::Change) {
                    this.sections_open = false;
                    cx.notify();
                }
            }),
        ];
        // What the style actions did shows in the window's toasts (spec
        // §1.3), over the panel.
        cx.set_global(super::style_library::StyleToasts(toasts));
        let view = cx.weak_entity();
        let selects = PageSelects {
            go: Some(Rc::new(move |section, id, window, cx| {
                view.update(cx, |this, cx| this.show_at(section, id, window, cx))
                    .ok();
            })),
            ..PageSelects::default()
        };
        Self {
            main: main.downgrade(),
            section,
            sections_open: false,
            search,
            focus: cx.focus_handle(),
            selects,
            scrolls: std::array::from_fn(|_| ScrollHandle::new()),
            _subscriptions: subscriptions,
        }
    }

    /// Shows `section`, clearing any search.
    pub(crate) fn show(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        self.sections_open = false;
        self.section = section;
        self.selects.goto = None;
        if !self.query(cx).is_empty() {
            self.search.set_text("", window, cx);
        }
        cx.notify();
    }

    /// Shows the card or row `id` on `section`'s page: opens the "More
    /// options" it is behind and scrolls to it.
    pub(crate) fn show_at(
        &mut self,
        section: Section,
        id: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.show(section, window, cx);
        self.selects.goto = Some(id.clone());
        let scroll = self.scrolls[section.index()].clone();
        let gap = UiTheme::read(cx).space(4.);
        self.selects.arrive = Some(Rc::new(move |bounds, window, _| {
            let mut offset = scroll.offset();
            offset.y = (offset.y - (bounds.top() - scroll.bounds().top()) + gap)
                .clamp(-scroll.max_offset().y, Pixels::ZERO);
            if offset != scroll.offset() {
                scroll.set_offset(offset);
                window.refresh();
            }
        }));
        cx.after(ARRIVE, move |this, _| {
            if this.selects.goto.as_ref() == Some(&id) {
                this.selects.goto = None;
            }
        })
        .detach();
        // The heading pressed is gone; keys go on in Settings.
        window.focus(&self.focus, cx);
        cx.notify();
    }

    /// The search field's text, trimmed.
    pub(crate) fn query(&self, cx: &App) -> String {
        self.search.read(cx).value().trim().to_owned()
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.main
            .update(cx, |main, cx| main.close_settings(window, cx))
            .ok();
    }

    /// Esc closes the section menu, else clears a search; returns whether
    /// it did, else Esc closes Settings. Popovers and dialogs in the page
    /// take Esc first.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.sections_open {
            self.sections_open = false;
        } else if !self.query(cx).is_empty() {
            self.search.set_text("", window, cx);
        } else {
            return false;
        }
        cx.notify();
        true
    }

    fn search_field(&self, theme: &UiTheme) -> impl IntoElement {
        InputGroup::new(
            "settings.search",
            Input::new(&self.search).aria_label(t!("settings-search")),
        )
        .addon(
            InputGroupAddon::new("settings.search.icon").child(muted_icon(
                LucideIcon::Search,
                metrics::ICON_SMALL,
                theme,
            )),
        )
        .h(scaled(theme, 30.))
        .bg(theme.colors.background)
    }

    fn footer(&self, theme: &UiTheme, cx: &App) -> impl IntoElement {
        let settings = crate::settings::get(cx);
        let signed_in = settings.account.as_ref().map(|account| {
            let host = crate::live::url_host(&account.server).to_owned();
            let name = if account.display_name.is_empty() {
                account.username.clone()
            } else {
                account.display_name.clone()
            };
            t!("settings-signed-in-as", name = name, host = host)
        });
        // The label names the build that is running; a stable build on the
        // beta channel is still a stable build.
        let version = match matty_update::Channel::default_for(crate::VERSION) {
            matty_update::Channel::Beta => t!("settings-version-beta", version = crate::VERSION),
            matty_update::Channel::Stable => t!("settings-version", version = crate::VERSION),
        };
        col(theme, 0.5)
            .px(theme.space(3.))
            .pb(theme.space(3.))
            .muted(theme)
            .children(signed_in.map(|line| div().truncate().child(line)))
            .child(div().truncate().child(version))
    }

    /// The title and the close button across the top of the panel.
    fn header(&self, theme: &UiTheme, cx: &App) -> impl IntoElement {
        h_flex()
            .relative()
            .flex_none()
            .h(scaled(theme, 44.))
            .px(theme.space(4.))
            .border_b_1()
            .border_color(theme.colors.border)
            .child(dialog_title("settings.title", cx).child(t!("prefs-title")))
            .child(dialog_close("settings.close", cx))
    }
}

impl Focusable for SettingsView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = UiTheme::read(cx).clone();
        let Some(main) = self.main.upgrade() else {
            return div().into_any_element();
        };
        let panel = panel_size(window.viewport_size(), &theme);
        let compact = panel.width < scaled(&theme, SECTION_LIST_WIDTH + PAGE_MIN_WIDTH);
        self.sections_open &= compact;
        let query = self.query(cx);
        let section = self.section;
        let selects = &mut self.selects;
        let page = (!self.sections_open).then(|| {
            main.update(cx, |main, cx| {
                if query.is_empty() {
                    main.settings_page(section, selects, window, cx)
                } else {
                    main.settings_search(&query, selects, window, cx)
                }
            })
        });
        let list = (!compact || self.sections_open).then(|| {
            section_list(
                section,
                !query.is_empty(),
                cx.processor(move |this, section, window, cx| this.show(section, window, cx)),
                cx,
            )
        });
        let search = row(&theme, 2.)
            .p(theme.space(3.))
            .children(compact.then(|| {
                style::tipped(
                    t!("prefs-sections"),
                    Button::new("settings.sections")
                        .aria_label(t!("prefs-sections"))
                        .size(ButtonSize::Icon)
                        .variant(ButtonVariant::Ghost)
                        .child(glyph(
                            if self.sections_open {
                                LucideIcon::X
                            } else {
                                LucideIcon::Menu
                            },
                            metrics::ICON,
                            theme.colors.foreground,
                            &theme,
                        ))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.sections_open = !this.sections_open;
                            cx.notify();
                        })),
                )
            }))
            .child(div().fill_w().child(self.search_field(&theme)));
        let sidebar = v_flex()
            .flex_shrink_0()
            .bg(theme.colors.muted)
            .border_color(theme.colors.border);
        let sidebar = if compact {
            sidebar.w_full().border_b_1()
        } else {
            sidebar
                .w(scaled(&theme, SECTION_LIST_WIDTH))
                .h_full()
                .border_r_1()
        };
        let sidebar = if let Some(list) = list {
            sidebar
                .h_full()
                .child(search)
                .child(div().fill_h().px(theme.space(1.)).child(list))
                .child(self.footer(&theme, cx))
        } else {
            sidebar.child(search)
        };
        let body = page.map(|page| {
            div().fill_w().min_h_0().bg(theme.colors.background).child(
                ScrollArea::new(("settings.page", section.index()))
                    .aria_label(section.label())
                    .track_scroll(&self.scrolls[section.index()])
                    .size_full()
                    .child(page),
            )
        });
        let layout = div().fill_h().flex();
        let layout = if compact { layout.flex_col() } else { layout };
        let layout = layout.child(sidebar).children(body);
        let root = v_flex()
            .key_context(actions::SETTINGS)
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| this.close(window, cx)))
            .on_action(cx.listener(|this, _: &FocusSearch, window, cx| {
                let focus = this.search.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            }))
            .on_action(cx.listener(|_, _: &actions::OpenSettings, _, _| {}))
            .size_full()
            .text_color(theme.colors.foreground)
            .font_family(theme.fonts.body.clone())
            .type_style(style::UI, &theme)
            .color_emoji()
            .child(self.header(&theme, cx))
            .child(layout);
        // Esc first closes the section menu or clears a search; its own key
        // context, around the view's, takes it before the panel does.
        let escape = cx.entity().downgrade();
        dismiss::on_escape(div().size_full(), move |window, cx| {
            escape
                .update(cx, |this, cx| this.escape(window, cx))
                .unwrap_or(false)
        })
        .child(root)
        .into_any_element()
    }
}

impl MainWindow {
    /// Opens Settings on `section`, or shows that section in the one open.
    pub(crate) fn open_settings(
        &mut self,
        section: Section,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(view) = &self.settings_host.view {
            view.update(cx, |view, cx| view.show(section, window, cx));
            return;
        }
        let main = cx.entity();
        let toasts = self.toasts.downgrade();
        let view = cx.new(|cx| SettingsView::new(&main, toasts, section, window, cx));
        self.settings_host.view = Some(view);
        self.settings_host.focus_view = true;
        self.settings_host.dialog.open(window, cx);
        cx.notify();
    }

    /// Opens Settings at one card or row, by id, unfolded and in view.
    pub(crate) fn open_settings_at(
        &mut self,
        section: Section,
        id: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_settings(section, window, cx);
        if let Some(view) = &self.settings_host.view {
            view.update(cx, |view, cx| view.show_at(section, id.into(), window, cx));
        }
    }

    pub(crate) fn close_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_host.dialog.close(window, cx);
        #[cfg(not(target_family = "wasm"))]
        self.forget_call_devices();
        if self.settings_host.view.take().is_some() {
            cx.notify();
        }
    }

    /// The Settings panel, drawn over the workspace while it is open.
    pub(super) fn settings_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let host = &mut self.settings_host;
        if !host.dialog.is_open() {
            // Esc, the close button or a click beside the panel closed it.
            host.view = None;
        }
        let view = host.view.clone();
        let panel = panel_size(window.viewport_size(), UiTheme::read(cx));
        let shown = view.clone();
        let element = dialog_with(
            "settings",
            &host.dialog,
            move |_, cx| {
                dialog_popup("settings.panel", t!("prefs-title"), cx)
                    .p_0()
                    .gap_0()
                    .w(panel.width)
                    .max_w(panel.width)
                    .h(panel.height)
                    .overflow_hidden()
                    .children(shown)
            },
            window,
            cx,
        )
        .accessibility_label(t!("prefs-title"));
        // Opening moves focus onto the panel; the view takes it from there
        // in the same frame, so its shortcuts work at once.
        if std::mem::take(&mut host.focus_view)
            && let Some(view) = view
        {
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
        }
        element.into_any_element()
    }
}
