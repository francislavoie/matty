//! What Matty shows and the rules it follows, for every app of ours: the
//! desktop app, the web app and the phone app read messages, channels and
//! typed text the same way because they all ask here.
//!
//! Nothing here draws, waits, or reads a file, the database or the network.
//! This crate must never depend on GPUI, the store or the sync engine
//! (`scripts/check-no-gpui.sh`).

pub mod acknowledgements;
pub mod attachments;
pub mod authors;
pub mod bookmarks;
pub mod choices;
pub mod colors;
pub mod custom_status;
pub mod deeplink;
pub mod dialogs;
pub mod emoji;
pub mod ephemeral;
pub mod file_kinds;
pub mod file_text;
pub mod forward;
pub mod groups;
pub mod integrations;
pub mod invites;
pub mod joins;
pub mod links;
pub mod meetings;
pub mod mentions;
pub mod messages;
pub mod notices;
pub mod outgoing;
pub mod own_emoji;
pub mod presence;
pub mod previews;
pub mod replies;
pub mod rights;
pub mod scheduled;
pub mod search_terms;
pub mod sections;
pub mod sidebar;
pub mod slash;
pub mod system;
pub mod teams;
pub mod threads;
pub mod usernames;
pub mod writing;
