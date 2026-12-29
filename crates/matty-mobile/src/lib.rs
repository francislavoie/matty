//! The bridge between Matty's core and the Flutter phone app in
//! `apps/mobile`. How it works, and how to add to it: `docs/mobile.md`.
//!
//! - [`api`] is everything Dart sees. `scripts/mobile bridge` reads it and
//!   writes the Dart code in `apps/mobile/lib/src/rust` and `frb_generated`
//!   here. Only public types and functions belong there.
//! - `account` finds a server and signs in to it.
//! - `session` keeps the open workspace and turns what the sync engine
//!   reports into rows.
//! - `display` works out how the user wants things shown.
//! - `interactive` keeps what integrations ask and answer.
//! - `code` finds what each piece of code is, for its color.
//! - `android` sets up HTTPS on Android.
//! - `watch` keeps the other servers connected, for their unread counts.
//! - `text` turns message Markdown into blocks and spans.
//! - `told` is the server admin's announcement.

mod account;
#[cfg(target_os = "android")]
mod android;
pub mod api;
mod code;
mod demo;
mod display;
mod interactive;
mod notices;
mod session;
mod text;
mod told;
mod watch;

#[cfg(test)]
mod tests;

// Written by `scripts/mobile bridge`, never by hand.
#[allow(clippy::all, clippy::unwrap_used, missing_docs, unsafe_code)]
#[rustfmt::skip]
mod frb_generated;
