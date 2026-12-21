//! The sync engine against a mock server.
//!
//! One binary for the crate, since each one links everything again. Add a
//! test file here and name it below; run one with
//! `cargo test -p matty-sync --test suite <file>::`.
#![allow(clippy::unwrap_used)] // Test helpers unwrap like the tests do.

mod account_preferences;
mod authors;
mod bookmarks;
mod bridge;
mod calls;
mod catch_up;
mod channel_info;
mod commands;
mod common;
mod directory;
mod events;
mod files;
mod gates;
mod handoff;
mod history;
mod initial_load;
mod lifecycle;
mod link_preview;
mod links;
mod listings;
mod offline;
mod outbox;
mod peek;
mod prefetch;
mod priority;
mod requests;
mod resync;
mod search;
mod sidebar_menu;
mod slash_commands;
mod teams;
mod thread;
mod thread_list;
