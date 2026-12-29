//! Typed client for the Mattermost REST API v4 and WebSocket.
//!
//! Owns HTTP, authentication headers, error mapping, rate limits and the
//! WebSocket event stream. Plain Rust: this crate must never depend on GPUI
//! (PLAN §6.1), which CI checks with `scripts/check-no-gpui.sh`.
//!
//! The client is async and runs on tokio (spike S2, option A): Matty drives it
//! from one background runtime and hands results to the UI through channels.

#[cfg(not(target_family = "wasm"))]
mod aside;
pub mod capabilities;
mod client;
mod endpoints;
pub(crate) mod error;
pub mod giphy;
pub mod models;
#[cfg(not(target_family = "wasm"))]
mod public;
pub mod rt;
#[cfg(not(target_family = "wasm"))]
mod tls;
pub mod ws;

pub use capabilities::{
    CustomBrand, Gates, HelpLinks, PasswordRules, ServerCapabilities, UnsupportedVersion, Version,
};
#[cfg(not(target_family = "wasm"))]
pub use client::download;
pub use client::{Client, Fetched, MAX_OUTSIDE_IMAGE, Sleeper, TokioSleeper, USER_AGENT};
pub use endpoints::apps::USER_AGENT as APPS_USER_AGENT;
pub use endpoints::browse::{ChannelPatch, NewChannel, ProfilePatch, SearchQuery, channel_handle};
pub use endpoints::files::{Contents, Progress, Upload, Uploaded};
pub use endpoints::posts::{Direction, NewPost, PostPatch, PostsQuery, ThreadQuery, ThreadsQuery};
pub use endpoints::push::PushDevice;
pub use endpoints::system::ProbeError;
pub use endpoints::teams::{InviteError, InviteOutcome, TeamPatch};
pub use endpoints::users::NO_SESSION_TOKEN;
pub use endpoints::users::{
    AccessToken, Credentials, MFA_BAD_CODE_ID, MFA_REQUIRED_ID, MfaSecret, SignedIn,
};
pub use error::{ApiError, Result};
#[cfg(not(target_family = "wasm"))]
pub use tls::https_config;
