//! What the app offers while the user types `@`, `~` or `:`, and what it asks
//! before a message that notifies many people.

use flutter_rust_bridge::frb;

use crate::api::rows::{Presence, SendPriority};
use crate::session::session;

/// Something to put in place of the word being typed, in a message or a search.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// What goes into the message, such as `@ada`.
    pub value: String,
    /// What it is called.
    pub label: String,
    /// More about it, or empty.
    pub detail: String,
    /// What to draw next to it.
    pub mark: SuggestionMark,
}

/// What a suggestion is, for the picture next to it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SuggestionMark {
    /// A person.
    Person {
        /// Their id, for their picture.
        user_id: String,
        /// Whether they are online, when known.
        presence: Option<Presence>,
    },
    /// Several people.
    Group,
    /// A channel.
    Channel {
        /// Only those who were added see it.
        private: bool,
    },
    /// A day, for a search.
    Day,
    /// An emoji.
    Emoji {
        /// Its name.
        name: String,
        /// The character, or empty for one of the server's own.
        emoji: String,
    },
}

/// The suggestions for a word.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suggested {
    /// The best first.
    pub rows: Vec<Suggestion>,
    /// The server was asked for more, which come as `CoreEvent::Suggestions`.
    pub waiting: bool,
}

/// The text of a box on both sides of the cursor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Halves {
    /// What comes before the cursor.
    pub before: String,
    /// What comes after it.
    pub after: String,
}

/// What to ask before a message goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Question {
    /// The question.
    pub title: String,
    /// What it means.
    pub text: String,
    /// What says yes, and sends it. Without one this says what to change in
    /// the message first.
    pub send: Option<String>,
    /// What to put right first, and what says so.
    pub instead: Option<Correction>,
}

/// A message put right.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Correction {
    /// What the button says.
    pub action: String,
    /// The message.
    pub text: String,
}

/// What goes with the word at the end of `before`, the text up to the cursor
/// in a box of a channel or of the thread `root_id` there. Emoji the user
/// picks `often` come first.
#[frb(sync)]
pub fn suggestions_for(
    channel_id: String,
    root_id: String,
    before: String,
    often: Vec<String>,
) -> Suggested {
    session().suggestions_for(channel_id, root_id, before, often)
}

/// Puts a suggestion's value in place of the word at the cursor.
#[frb(sync)]
pub fn complete(before: String, after: String, value: String) -> Halves {
    let (before, after) = matty_model::mentions::complete(&before, &after, &value);
    Halves { before, after }
}

/// The questions to ask before `text` is sent to a channel, or to the thread
/// `root_id` there, marked as `priority` says and with that many `files`: when
/// something in it looks like a slip, or it notifies many people. A message to
/// send `later` goes without the ones about now.
#[frb(sync)]
pub fn ask_before_sending(
    channel_id: String,
    root_id: String,
    text: String,
    priority: Option<SendPriority>,
    files: i32,
    later: bool,
) -> Vec<Question> {
    session().ask_before_sending(&channel_id, &root_id, &text, priority, files, later)
}

/// How often, in minutes, an urgent message can notify until it is
/// acknowledged, when the user may send one that does.
#[frb(sync)]
pub fn notifies_every() -> Option<u32> {
    session().notifies_every()
}
