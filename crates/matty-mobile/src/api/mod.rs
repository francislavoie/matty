//! What Dart sees: signing in to an [`account`], [`actions`] it can call, what
//! the user can change about themselves ([`you`]), the [`details`] an admin added to profiles, slash [`commands`], [`code`] in
//! colors,
//! [`suggestions`] while they type, [`attachments`], messages that
//! [`burn`] once read, their own [`choices`], [`own_emoji`], what [`integrations`] ask and
//! managing them ([`hooks`]),
//! help with a [`search`] and with [`writing`] Markdown, and the [`rows`] it draws.

pub mod account;
pub mod actions;
pub mod attachments;
pub mod burn;
pub mod choices;
pub mod code;
pub mod commands;
pub mod details;
pub mod groups;
pub mod hooks;
pub mod integrations;
pub mod own_emoji;
pub mod rows;
pub mod search;
pub mod sections;
pub mod suggestions;
pub mod teams;
pub mod writing;
pub mod you;
