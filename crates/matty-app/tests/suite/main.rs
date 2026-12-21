//! The app's windows, driven as a person drives them.
//!
//! One binary for the crate, since each one links everything again. Add a
//! test file here and name it below; run one with
//! `cargo test -p matty-app --test suite <file>::`.
#![allow(clippy::unwrap_used)] // Test helpers unwrap like the tests do.

mod about_signed_out;
mod accessible_surfaces;
mod app_menu;
mod author_profile;
mod calls;
mod close_keeps_running;
mod code_block_wheel;
mod common;
mod composer;
mod expired_add_server;
mod first_minutes;
mod go_to_keys;
mod hover_follows_pointer;
mod keyboard_only;
mod keymap_reach;
mod menu_reach;
mod new_message;
mod notifications;
mod quick_switcher;
mod settings_search;
mod show_more;
mod sidebar_focus;
mod sidebar_peek;
mod sidebar_places;
mod split_view;
mod team_join;
mod team_switch;
mod team_switcher;
mod text_drag;
mod transcript_jumps;
mod window_chrome;
