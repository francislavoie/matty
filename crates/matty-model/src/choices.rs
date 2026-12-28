//! What the user chose that Mattermost has no setting for: people whose
//! messages they hid, words they muted, and when a channel's mute ends. Each is
//! the user's own preference on the server, so every Matty they use follows.

use std::collections::{HashMap, HashSet};

use matty_api::models::Preference;

use crate::links::web_host;

/// The people hidden: the person's id as name, "true" as value.
pub const HIDDEN_PEOPLE: &str = "matty_hidden_users";

/// The muted words: one preference, one word or phrase a line.
pub const MUTED_WORDS: &str = "matty_muted_words";

/// When each timed mute ends: the channel's id as name, Unix milliseconds as
/// value. 0 is a mute that ended or was changed by hand.
pub const MUTE_UNTIL: &str = "matty_mute_until";

/// When a snoozed thread comes back: its first message's id as name, Unix
/// milliseconds as value.
pub const THREAD_SNOOZE: &str = "matty_thread_snooze";

/// When a thread was pinned to the top of the list, the same way.
pub const THREAD_PIN: &str = "matty_thread_pin";

/// When a snoozed mention comes back, by the message's id.
pub const MENTION_SNOOZE: &str = "matty_mention_snooze";

/// The mentions marked done: the message's id as name, "true" as value.
pub const MENTION_DONE: &str = "matty_mention_done";

/// The saved messages marked done, the same way.
pub const SAVED_DONE: &str = "matty_saved_done";

/// Private notes on people, by their id.
pub const PERSON_NOTES: &str = "matty_user_notes";

/// Private notes on channels, by their id.
pub const CHANNEL_NOTES: &str = "matty_channel_notes";

/// Private notes on saved messages, by their id.
pub const SAVED_NOTES: &str = "matty_saved_notes";

/// The user's own names for channels and conversations, by channel id.
pub const OWN_NAMES: &str = "matty_channel_aliases";

/// The longest such name, in characters.
pub const OWN_NAME_MAX: usize = 64;

/// The color tags on channels: the channel's id as name, a
/// [`ColorTag::name`] as value.
pub const TAGS: &str = "matty_channel_tags";

/// The channels off the list, by id: [`HIDDEN`] or [`HIDDEN_UNTIL_NEW`].
pub const HIDDEN_CHANNELS: &str = "matty_hidden_channels";

/// Hides a channel until the user is mentioned there.
pub const HIDDEN: &str = "1";

/// Hides a channel until something new is posted in it.
pub const HIDDEN_UNTIL_NEW: &str = "new";

/// The days saved messages are to be done by, by the message's id, as
/// `YYYY-MM-DD`.
pub const SAVED_DUE: &str = "matty_saved_due";

/// The user's own links for a channel, by its id: a list of names and
/// addresses as JSON.
pub const CHANNEL_LINKS: &str = "matty_channel_links";

/// At most this many links on a channel.
pub const LINKS_MAX: usize = 10;

/// At most this many characters in a link's name.
pub const LINK_LABEL_MAX: usize = 40;

/// The server's limit on a preference's value, in characters.
pub const VALUE_MAX: usize = 2000;

/// At most this many characters of muted words.
pub const WORDS_MAX: usize = VALUE_MAX;

/// A color the user marks a channel with, as Finder's tags are.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[allow(missing_docs)]
pub enum ColorTag {
    Red,
    Orange,
    Yellow,
    Green,
    Blue,
    Purple,
}

impl ColorTag {
    /// Every one, in the order offered.
    pub const ALL: [Self; 6] = [
        Self::Red,
        Self::Orange,
        Self::Yellow,
        Self::Green,
        Self::Blue,
        Self::Purple,
    ];

    /// The name it is kept by.
    pub fn name(self) -> &'static str {
        match self {
            Self::Red => "red",
            Self::Orange => "orange",
            Self::Yellow => "yellow",
            Self::Green => "green",
            Self::Blue => "blue",
            Self::Purple => "purple",
        }
    }

    /// The one kept by that name.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tag| tag.name() == name)
    }

    /// Mid tones that hold up on light and dark lists alike, as `0xRRGGBB`.
    pub fn rgb(self) -> u32 {
        match self {
            Self::Red => 0xe5484d,
            Self::Orange => 0xf76b15,
            Self::Yellow => 0xe2a336,
            Self::Green => 0x30a46c,
            Self::Blue => 0x0090ff,
            Self::Purple => 0x8e4ec6,
        }
    }
}

/// The longest private note, in characters.
pub const NOTE_MAX: usize = 300;

/// One of the user's own preferences, as saved and as compared.
pub fn preference(category: &str, name: &str, value: impl ToString) -> Preference {
    Preference {
        user_id: String::new(),
        category: category.to_string(),
        name: name.to_string(),
        value: value.to_string(),
    }
}

/// A private note as it is kept: on one line, at most [`NOTE_MAX`]
/// characters.
pub fn one_line(note: &str) -> String {
    let line = note.split_whitespace().collect::<Vec<_>>().join(" ");
    line.chars().take(NOTE_MAX).collect()
}

/// A channel's links from their preference's value, as (name, address), oldest
/// first.
pub fn parse_links(value: &str) -> Vec<(String, String)> {
    serde_json::from_str(value).unwrap_or_default()
}

/// Adds `url` named `label` to a channel's links, or renames it there. The
/// oldest goes when there are [`LINKS_MAX`].
pub fn add_link(links: &mut Vec<(String, String)>, label: &str, url: &str) {
    links.retain(|(_, kept)| kept != url);
    let label = one_line(label).chars().take(LINK_LABEL_MAX).collect();
    links.push((label, url.to_owned()));
    links.drain(..links.len().saturating_sub(LINKS_MAX));
}

/// The value that keeps `links`, without the oldest where not all fit, or
/// empty when there are none.
pub fn links_value(mut links: &[(String, String)]) -> String {
    while !links.is_empty() {
        let value = serde_json::to_string(links).unwrap_or_default();
        if value.chars().count() <= VALUE_MAX {
            return value;
        }
        links = &links[1..];
    }
    String::new()
}

/// What to call a link without a name: its address without `https://`, or only
/// its site when the address is written so that another one seems to be there.
pub fn link_label(url: &str) -> String {
    let address = url
        .trim_start_matches("https://")
        .trim_start_matches("http://");
    let site = address.split(['/', '?', '#']).next().unwrap_or_default();
    let site = site.split(':').next().unwrap_or_default().to_lowercase();
    match web_host(url) {
        Some(host) if site.strip_prefix("www.").unwrap_or(&site) != host => host,
        _ => address.trim_end_matches('/').to_owned(),
    }
}

/// The names set to "true" in `category`.
pub fn names_in(preferences: &[Preference], category: &str) -> HashSet<String> {
    preferences
        .iter()
        .filter(|p| p.category == category && p.value == "true")
        .map(|p| p.name.clone())
        .collect()
}

/// The preference that keeps `words`.
pub fn words_preference(words: &[String]) -> Preference {
    preference(MUTED_WORDS, "list", words.join("\n"))
}

/// The muted words, from the user's preferences.
pub fn muted_words(preferences: &[Preference]) -> Vec<String> {
    preferences
        .iter()
        .find(|p| p.category == MUTED_WORDS)
        .map(|p| parse_words(&p.value))
        .unwrap_or_default()
}

/// One word or phrase a line, trimmed, lowercase, without repeats.
pub fn parse_words(value: &str) -> Vec<String> {
    let mut words: Vec<String> = Vec::new();
    for word in value.lines().map(|line| line.trim().to_lowercase()) {
        if !word.is_empty() && !words.contains(&word) {
            words.push(word);
        }
    }
    words
}

/// Whether `text` holds one of `words` as a whole word or phrase.
pub fn holds_word(text: &str, words: &[String]) -> bool {
    if words.is_empty() {
        return false;
    }
    let text = text.to_lowercase();
    words.iter().any(|word| {
        text.match_indices(word.as_str()).any(|(at, found)| {
            let before = text[..at].chars().next_back();
            let after = text[at + found.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
    })
}

/// Whether the user hid a message by `author_id` saying `text`, the person or a
/// word in it.
pub fn hides(preferences: &[Preference], author_id: &str, text: &str) -> bool {
    names_in(preferences, HIDDEN_PEOPLE).contains(author_id)
        || holds_word(text, &muted_words(preferences))
}

/// When each timed mute ends, by channel.
pub fn mute_ends(preferences: &[Preference]) -> HashMap<String, i64> {
    preferences
        .iter()
        .filter(|p| p.category == MUTE_UNTIL)
        .filter_map(|p| {
            let until = p.value.parse::<i64>().ok().filter(|until| *until > 0)?;
            Some((p.name.clone(), until))
        })
        .collect()
}

/// The preference that records `channel`'s mute ending at `until`, or clears
/// it with 0.
pub fn mute_until(channel: &str, until: Option<i64>) -> Preference {
    preference(MUTE_UNTIL, channel, until.unwrap_or(0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_hidden_person_or_a_muted_word_hides_a_message() {
        let kept = [
            preference(HIDDEN_PEOPLE, "cyd", "true"),
            preference(HIDDEN_PEOPLE, "bea", "false"),
            words_preference(&["spoiler".into()]),
        ];
        assert!(hides(&kept, "cyd", "Hi"));
        assert!(hides(&kept, "bea", "A spoiler!"));
        assert!(!hides(&kept, "bea", "Hi"));
        assert!(!hides(&[], "cyd", "Hi"));
    }

    #[test]
    fn muted_words_match_whole_words_and_phrases() {
        let words = parse_words("Spoiler\n  release date \n\nspoiler");
        assert_eq!(words, ["spoiler", "release date"]);
        assert!(holds_word("No SPOILERS? Spoiler!", &words));
        assert!(holds_word("the release date moved", &words));
        assert!(!holds_word("spoilers only", &words));
        assert!(!holds_word("release dates", &words));
        assert!(!holds_word("anything", &[]));
    }

    #[test]
    fn a_channel_keeps_its_newest_links() {
        let mut links = Vec::new();
        for at in 0..12 {
            add_link(
                &mut links,
                &format!("Page {at}"),
                &format!("https://e.test/{at}"),
            );
        }
        assert_eq!(links.len(), LINKS_MAX);
        add_link(&mut links, " New\nname ", "https://e.test/5");
        assert_eq!(links.len(), LINKS_MAX);
        assert_eq!(
            links[9],
            ("New name".to_owned(), "https://e.test/5".to_owned())
        );
        assert_eq!(parse_links(&links_value(&links)), links);

        add_link(
            &mut links,
            "Long",
            &format!("https://e.test/{}", "a".repeat(1900)),
        );
        assert_eq!(parse_links(&links_value(&links)).last(), links.last());
        assert!(links_value(&links).chars().count() <= VALUE_MAX);
        assert_eq!(links_value(&[]), "");
    }

    #[test]
    fn a_link_is_not_named_after_a_site_it_does_not_go_to() {
        assert_eq!(link_label("https://e.test/a?b=c@d"), "e.test/a?b=c@d");
        assert_eq!(link_label("http://e.test/"), "e.test");
        assert_eq!(link_label("https://www.E.test:80/a"), "www.E.test:80/a");
        for trick in [
            "https://bank.test@evil.test/a",
            "https://bank.test:x@evil.test/a",
            "https:///bank.test@evil.test/a",
            "https://\\bank.test@evil.test/a",
        ] {
            assert_eq!(link_label(trick), "evil.test", "{trick}");
        }
        assert_eq!(link_label("https://evil.test\\@bank.test/a"), "evil.test");
    }

    #[test]
    fn ended_mutes_are_not_read_back() {
        let ends = mute_ends(&[
            mute_until("town", Some(5)),
            mute_until("gone", None),
            preference("favorite_channel", "town", true),
        ]);
        assert_eq!(ends, HashMap::from([("town".to_owned(), 5)]));
    }
}
