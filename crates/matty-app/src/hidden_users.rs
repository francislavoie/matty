//! Hidden people (#1490): the user can hide someone's messages, as
//! Discord's block and Slack's "Hide messages" do. Their posts fold to a
//! line with Show, their files and previews stay out, and they don't
//! notify. Mattermost has no such list, so it is the user's own
//! preference (category [`CATEGORY`], the person's id as name, "true"),
//! synced to their other Matty windows and devices. The posts still
//! reach the server and count as unread; this only changes what Matty
//! draws.
//!
//! Muted words (#1493) work the same way, as Discord's and X's do: a post
//! that holds one folds and doesn't notify. They are one preference in
//! [`WORDS_CATEGORY`], one word or phrase a line.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::{App, Global};
use matty_api::models::Preference;
use matty_model::choices::holds_word;
pub use matty_model::choices::{
    HIDDEN_PEOPLE as CATEGORY, MUTED_WORDS as WORDS_CATEGORY, WORDS_MAX, hides,
    muted_words as words_from_preferences, parse_words, words_preference,
};

use crate::people_lists::{Save, names_in, preference};

/// The people hidden, the posts shown anyway this session, and how the
/// signed-in window saves a change. Views observe this global to redraw.
#[derive(Clone, Default)]
pub struct HiddenUsers {
    people: Rc<HashSet<String>>,
    /// Muted words and phrases, lowercase.
    words: Rc<Vec<String>>,
    shown: Rc<HashSet<String>>,
    save: Option<Save>,
}

impl Global for HiddenUsers {}

impl HiddenUsers {
    /// No one hidden yet; changes go through `save`.
    pub fn new(save: Save) -> Self {
        Self {
            save: Some(save),
            ..Self::default()
        }
    }
}

/// Takes the lists from the user's preferences.
pub fn load(preferences: &[Preference], cx: &mut App) {
    let people = names_in(preferences, CATEGORY);
    let words = words_from_preferences(preferences);
    let mut hidden = cx.try_global::<HiddenUsers>().cloned().unwrap_or_default();
    if *hidden.people != people || *hidden.words != words {
        hidden.people = Rc::new(people);
        hidden.words = Rc::new(words);
        cx.set_global(hidden);
    }
}

/// The muted words, for the settings page.
pub fn words(cx: &App) -> Vec<String> {
    cx.try_global::<HiddenUsers>()
        .map(|hidden| (*hidden.words).clone())
        .unwrap_or_default()
}

/// Whether `text` holds a muted word.
pub fn muted(text: &str, cx: &App) -> bool {
    cx.try_global::<HiddenUsers>()
        .is_some_and(|hidden| holds_word(text, &hidden.words))
}

/// Replaces the muted words, at once here and then on the server.
/// Returns false when they are too long to keep.
pub fn set_words(words: Vec<String>, cx: &mut App) -> bool {
    let Some(mut hidden) = cx.try_global::<HiddenUsers>().cloned() else {
        return false;
    };
    let words_kept = words_preference(&words);
    if words_kept.value.chars().count() > WORDS_MAX {
        return false;
    }
    let keep = !words.is_empty();
    hidden.words = Rc::new(words);
    let save = hidden.save.clone();
    cx.set_global(hidden);
    if let Some(save) = save {
        save(vec![words_kept], keep, cx);
    }
    true
}

/// The people hidden, by user id, for the settings page (#1574).
pub fn people(cx: &App) -> Vec<String> {
    let mut people: Vec<String> = cx
        .try_global::<HiddenUsers>()
        .map(|hidden| hidden.people.iter().cloned().collect())
        .unwrap_or_default();
    people.sort();
    people
}

/// "Show all" on the settings page (#1574): every hidden message comes
/// back on this device.
pub fn show_all_posts(cx: &mut App) {
    crate::settings::change(cx, |settings| settings.hidden_posts.clear());
    // Views remeasure their rows when this global changes.
    if let Some(hidden) = cx.try_global::<HiddenUsers>().cloned() {
        cx.set_global(hidden);
    }
}

pub fn hidden(user_id: &str, cx: &App) -> bool {
    !user_id.is_empty()
        && cx
            .try_global::<HiddenUsers>()
            .is_some_and(|hidden| hidden.people.contains(user_id))
}

/// Why a post folds away.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fold {
    /// Its author is hidden.
    Person,
    /// It holds a muted word.
    Word,
    /// The user hid this one message on this device (#1566).
    Message,
}

/// Whether the post `post_id` by `author_id` saying `text` folds away,
/// and why, unless the user has shown it.
pub fn folds(author_id: &str, post_id: &str, text: &str, cx: &App) -> Option<Fold> {
    let hidden = cx.try_global::<HiddenUsers>()?;
    if hidden.shown.contains(post_id) {
        return None;
    }
    if hidden_post(post_id, cx) {
        Some(Fold::Message)
    } else if !author_id.is_empty() && hidden.people.contains(author_id) {
        Some(Fold::Person)
    } else if holds_word(text, &hidden.words) {
        Some(Fold::Word)
    } else {
        None
    }
}

/// Whether the user hid the message `post_id` on this device.
fn hidden_post(post_id: &str, cx: &App) -> bool {
    crate::settings::get(cx)
        .hidden_posts
        .iter()
        .any(|id| id == post_id)
}

/// "Hide message" (#1566): folds the message `post_id` on this device, or
/// with `hide` false brings it back. Mattermost can't hide one post; this
/// is for a spoiler or a bot's wall of output, and never reaches the
/// server.
pub fn hide_post(post_id: &str, hide: bool, cx: &mut App) {
    crate::settings::change(cx, |settings| settings.hide_post(post_id, hide));
    // Views remeasure their rows when this global changes.
    let Some(mut hidden) = cx.try_global::<HiddenUsers>().cloned() else {
        return;
    };
    let mut shown = (*hidden.shown).clone();
    shown.remove(post_id);
    hidden.shown = Rc::new(shown);
    cx.set_global(hidden);
}

/// Shows one folded post, for this session.
pub fn show(post_id: &str, cx: &mut App) {
    let Some(mut hidden) = cx.try_global::<HiddenUsers>().cloned() else {
        return;
    };
    let mut shown = (*hidden.shown).clone();
    if shown.insert(post_id.to_string()) {
        hidden.shown = Rc::new(shown);
        cx.set_global(hidden);
    }
}

/// Whether the list can change here: a window is signed in.
pub fn editable(cx: &App) -> bool {
    cx.try_global::<HiddenUsers>()
        .is_some_and(|hidden| hidden.save.is_some())
}

/// Hides `user_id` or shows them again, at once here and then on the
/// server.
pub fn set(user_id: &str, hide: bool, cx: &mut App) {
    let Some(mut hidden) = cx.try_global::<HiddenUsers>().cloned() else {
        return;
    };
    let mut people = (*hidden.people).clone();
    let changed = if hide {
        people.insert(user_id.to_string())
    } else {
        people.remove(user_id)
    };
    if !changed {
        return;
    }
    hidden.people = Rc::new(people);
    let save = hidden.save.clone();
    cx.set_global(hidden);
    if let Some(save) = save {
        save(vec![preference(CATEGORY, user_id, true)], hide, cx);
    }
}
