//! The API client against recorded responses and scripted sockets.
//!
//! One binary for the crate, since each one links everything again. Add a
//! test file here and name it below; run one with
//! `cargo test -p matty-api --test suite <file>::`.
#![allow(clippy::unwrap_used)] // Test helpers unwrap like the tests do.

#[path = "../common/mod.rs"]
mod common;

mod bookmarks_apps;
mod browse;
mod calls;
mod commands;
mod files;
mod fixtures;
mod http_core;
mod initial_load;
mod login;
mod network_change;
mod posts;
mod ws;
mod ws_events;
mod ws_liveness;
mod ws_reconnect;
mod ws_seq;
