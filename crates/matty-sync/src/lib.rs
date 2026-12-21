//! The sync engine: merges REST responses and WebSocket events into the store
//! and publishes immutable snapshots and typed change sets for the views.
//!
//! It is the only writer to `matty-store` (PLAN §6.4). Plain Rust: this crate
//! must never depend on GPUI.
//!
//! The engine runs on its own thread with a single-threaded tokio runtime
//! (option A of PLAN §6.2). The app holds a [`SyncHandle`]: it sends
//! [`Command`]s and receives [`ChangeSet`]s over channels that work on any
//! executor, so the UI never touches the runtime, the database, or a lock the
//! sync thread holds.

mod apps;
mod bookmarks;
mod bridge;
mod calls;
mod catch_up;
mod change;
mod commands;
mod download;
mod engine;
mod events;
mod images;
pub mod io;
mod load;
mod muted;
#[cfg(not(target_family = "wasm"))]
mod netwatch;
mod outbox;
mod presence;
mod priority;
mod request;
pub mod slash;
mod typing;
#[cfg(not(target_family = "wasm"))]
mod wake;
#[cfg(target_family = "wasm")]
mod web;

pub use apps::{AppAnswer, AppCommand, DIALOG_URL as APP_DIALOG_URL, DYNAMIC as APP_LOOKUP_SOURCE};
pub use bookmarks::BookmarkCommand;
pub use bridge::{SyncHandle, spawn, spawn_at, spawn_demo};
pub use calls::{CallsCommand, ChannelCall, ServerCalls};
pub use change::{
    Answered, Arrived, ChangeSet, CommandError, Connection, DownloadState, ImageSize, LinkAnswer,
    LinkQuery, Listing, POSTS_WINDOW, Picture, Reacted, UploadState,
};
pub use commands::{LISTING_PAGE, MOST_PEOPLE};
pub use engine::Command;
/// Deletes an account's database and media cache after sign out.
pub use matty_store::forget as forget_account;
pub use matty_store::outbox::Outgoing;
/// Where an account's copies of files attached while offline live.
pub use matty_store::outbox::copies_dir as outbox_dir;
/// The key that names one account's files, and where those files live
/// for a saved key (#206).
pub use matty_store::{
    account_key, is_account_key, media::dir_for_key as media_dir_for_key,
    path_for_key as database_path_for_key,
};
pub use request::{GroupChange, IntegrationChange, Request};
