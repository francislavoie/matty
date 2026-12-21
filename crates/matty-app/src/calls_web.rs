//! Calls on the web: none, since a call needs the desktop's media engine. A
//! call's post opens in the browser. Same API as `calls.rs` and
//! `main_window/calls.rs`, so what shows calls compiles unchanged.

use gpui_kit::{AnyElement, App, Context, ElementId, SharedString, Window};

use crate::main_window::MainWindow;

pub const AVAILABLE: bool = false;

#[allow(dead_code)] // Read where there are calls.
pub struct Channel<'a> {
    pub id: &'a str,
    pub name: &'a SharedString,
    pub kind: &'static str,
}

/// No post is drawn as a call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallPost {}

impl CallPost {
    pub fn of(_: &matty_api::models::Post) -> Option<Self> {
        None
    }
}

pub fn init(_: &mut App) {}

pub fn follow<T: 'static>(_: &mut Context<T>, _: impl Fn(&mut T, &mut Context<T>) + 'static) {}

pub fn in_call(_: &App) -> bool {
    false
}

pub fn bar_room(_: &App) -> Option<AnyElement> {
    None
}

pub fn pill_room(_: &App) -> Option<AnyElement> {
    None
}

pub fn bar(_: &App) -> Option<AnyElement> {
    None
}

pub fn pill(_: bool, _: &mut App) -> Option<AnyElement> {
    None
}

pub fn header_button(_: &Channel, _: bool, _: &App) -> Option<AnyElement> {
    None
}

pub fn post_card(
    _: ElementId,
    _: ElementId,
    _: SharedString,
    post: &CallPost,
    _: &App,
) -> Option<AnyElement> {
    match *post {}
}

impl MainWindow {
    pub(crate) fn follow_calls(_: &mut Window, _: &mut Context<Self>) {}

    pub(crate) fn add_calls_server(
        &self,
        _: &str,
        _: matty_sync::SyncHandle,
        _: &mut Context<Self>,
    ) {
    }

    pub(crate) fn sync_calls_servers(&self, _: &mut Context<Self>) {}

    pub(crate) fn leave_calls_of(&self, _: &str, _: &mut Context<Self>) {}

    pub(crate) fn heard_calls(&self, _: &str, _: &matty_sync::ChangeSet, _: &mut Context<Self>) {}

    pub(crate) fn start_or_join_call(
        &mut self,
        _: &crate::actions::StartOrJoinCall,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
    }
}
