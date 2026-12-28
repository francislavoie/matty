//! How messages from the system read: who joined, left, was added or
//! removed, many of them in one row, and what changed in a channel, in the
//! web app's wording.

use std::collections::HashMap;

use matty_api::models::{Post, User};

/// Who is looking, and how people are called.
pub struct People<'a> {
    /// The id of the user, who is "You".
    pub me: &'a str,
    /// Those known so far, by id.
    pub users: &'a HashMap<String, User>,
    /// How a person's name reads.
    pub name: &'a dyn Fn(&User) -> String,
}

impl People<'_> {
    /// The name of the person with `id`, or "Someone" while not loaded.
    fn name_of(&self, id: &str) -> String {
        (self.users.get(id)).map_or_else(|| "Someone".into(), |user| (self.name)(user))
    }
}

/// A string prop, or empty.
fn prop<'a>(post: &'a Post, key: &str) -> &'a str {
    post.props
        .get(key)
        .and_then(|value| value.as_str())
        .unwrap_or_default()
}

/// How a system message names someone: "You" for the viewer, then their
/// display name, then the username the post carries, then "Someone".
fn person(id: &str, username: &str, people: &People<'_>) -> String {
    if !id.is_empty() && id == people.me {
        return "You".into();
    }
    if username.is_empty() || people.users.contains_key(id) {
        people.name_of(id)
    } else {
        format!("@{username}")
    }
}

/// What a join, leave, add or remove did, worded as the web app does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verb {
    JoinChannel,
    JoinChannelAsGuest,
    LeaveChannel,
    AddToChannel,
    AddGuestToChannel,
    RemoveFromChannel,
    JoinTeam,
    LeaveTeam,
    AddToTeam,
    RemoveFromTeam,
}

impl Verb {
    fn of(kind: &str) -> Option<Self> {
        Some(match kind {
            "system_join_channel" => Self::JoinChannel,
            "system_guest_join_channel" => Self::JoinChannelAsGuest,
            "system_leave_channel" => Self::LeaveChannel,
            "system_add_to_channel" => Self::AddToChannel,
            "system_add_guest_to_chan" => Self::AddGuestToChannel,
            "system_remove_from_channel" => Self::RemoveFromChannel,
            "system_join_team" => Self::JoinTeam,
            "system_leave_team" => Self::LeaveTeam,
            "system_add_to_team" => Self::AddToTeam,
            "system_remove_from_team" => Self::RemoveFromTeam,
            _ => return None,
        })
    }

    /// The predicate after `names`, without the actor of an add. As in
    /// the web app, an add takes "were" for you or three or more people
    /// ("You were added", "Ada and Sam added"), a removal "was" for one
    /// other person.
    fn words(self, names: &[String]) -> &'static str {
        let you = matches!(names, [only] if only == "You");
        let were = you || names.len() > 1;
        let were_added = you || names.len() > 2;
        match self {
            Self::JoinChannel => "joined the channel",
            Self::JoinChannelAsGuest => "joined the channel as a guest",
            Self::LeaveChannel => "left the channel",
            Self::AddToChannel if were_added => "were added to the channel by",
            Self::AddToChannel => "added to the channel by",
            Self::AddGuestToChannel if were_added => "were added to the channel as a guest by",
            Self::AddGuestToChannel => "added to the channel as a guest by",
            Self::RemoveFromChannel if were => "were removed from the channel",
            Self::RemoveFromChannel => "was removed from the channel",
            Self::JoinTeam => "joined the team",
            Self::LeaveTeam => "left the team",
            Self::AddToTeam if were_added => "were added to the team by",
            Self::AddToTeam => "added to the team by",
            Self::RemoveFromTeam if were => "were removed from the team",
            Self::RemoveFromTeam => "was removed from the team",
        }
    }
}

/// One join, leave, add or remove: who it happened to and, for an add,
/// who did it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Activity {
    verb: Verb,
    who: String,
    by: Option<String>,
}

impl Activity {
    /// What `post` says of that kind, if it does.
    pub fn of(post: &Post, people: &People<'_>) -> Option<Self> {
        let verb = Verb::of(&post.kind)?;
        let name = |id_key: &str, name_key: &str, fallback_id: &str| {
            let id = Some(prop(post, id_key))
                .filter(|id| !id.is_empty())
                .unwrap_or(fallback_id);
            person(id, prop(post, name_key), people)
        };
        let actor = || person(&post.user_id, prop(post, "username"), people);
        Some(match verb {
            Verb::AddToChannel | Verb::AddGuestToChannel | Verb::AddToTeam => Self {
                verb,
                who: name("addedUserId", "addedUsername", ""),
                by: Some(actor()),
            },
            Verb::RemoveFromChannel | Verb::RemoveFromTeam => Self {
                verb,
                who: name("removedUserId", "removedUsername", &post.user_id),
                by: None,
            },
            _ => Self {
                verb,
                who: actor(),
                by: None,
            },
        })
    }
}

/// "Ada", "Ada and Sam", "Ada, Sam and Lena", "Ada, Sam and 3 others".
pub fn name_list(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [first, second] => format!("{first} and {second}"),
        [first, second, third] => format!("{first}, {second} and {third}"),
        [first, second, rest @ ..] => format!("{first}, {second} and {} others", rest.len()),
    }
}

/// One sentence per kind of change, in the order they first happened, a
/// line each: "Ada, Sam and 3 others joined the channel.\nLena left the
/// channel."
pub fn activity_text(entries: &[Activity]) -> String {
    let mut groups: Vec<(Verb, Option<&str>, Vec<String>)> = Vec::new();
    for entry in entries {
        let by = entry.by.as_deref();
        let group = match groups
            .iter_mut()
            .position(|(verb, actor, _)| *verb == entry.verb && *actor == by)
        {
            Some(index) => &mut groups[index],
            None => {
                groups.push((entry.verb, by, Vec::new()));
                groups.last_mut().expect("just pushed")
            }
        };
        if !group.2.contains(&entry.who) {
            // The user comes first, as in the web app.
            let at = if entry.who == "You" { 0 } else { group.2.len() };
            group.2.insert(at, entry.who.clone());
        }
    }
    groups
        .iter()
        .map(|(verb, by, names)| {
            let words = verb.words(names);
            match by {
                Some(by) => format!("{} {words} {by}.", name_list(names)),
                None => format!("{} {words}.", name_list(names)),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The sentence for a system post other than a join or leave, in the web
/// app's wording; the server's own text for types Matty does not word
/// itself. `None` when there is nothing to say.
pub fn system_text(post: &Post, people: &People<'_>) -> Option<String> {
    if let Some(activity) = Activity::of(post, people) {
        return Some(activity_text(&[activity]));
    }
    let actor = || person(&post.user_id, prop(post, "username"), people);
    let server_text = || Some(post.message.trim().to_string()).filter(|text| !text.is_empty());
    let change = |what: &str, old: &str, new: &str| {
        let (old, new) = (prop(post, old).trim(), prop(post, new).trim());
        match (old.is_empty(), new.is_empty()) {
            (true, true) => server_text(),
            (false, true) => Some(format!(
                "{} removed the channel {what} (was: {old})",
                actor()
            )),
            (true, false) => Some(format!("{} updated the channel {what} to: {new}", actor())),
            (false, false) => Some(format!(
                "{} updated the channel {what} from: {old} to: {new}",
                actor()
            )),
        }
    };
    match post.kind.as_str() {
        "system_header_change" => change("header", "old_header", "new_header"),
        "system_purpose_change" => change("purpose", "old_purpose", "new_purpose"),
        "system_displayname_change" => change("display name", "old_displayname", "new_displayname"),
        "system_channel_deleted" => Some(format!("{} archived the channel", actor())),
        "system_channel_restored" => Some(format!("{} unarchived the channel", actor())),
        _ => server_text(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_and_removals_read_as_the_web_app_words_them() {
        let entry = |verb, who: &str, by: Option<&str>| Activity {
            verb,
            who: who.to_owned(),
            by: by.map(str::to_owned),
        };
        let add = |who: &[&str]| {
            activity_text(
                &who.iter()
                    .map(|who| entry(Verb::AddToChannel, who, Some("Ada")))
                    .collect::<Vec<_>>(),
            )
        };
        assert_eq!(add(&["You"]), "You were added to the channel by Ada.");
        assert_eq!(add(&["Sam"]), "Sam added to the channel by Ada.");
        assert_eq!(
            add(&["Sam", "Lena"]),
            "Sam and Lena added to the channel by Ada."
        );
        assert_eq!(
            add(&["Sam", "Lena", "Zed"]),
            "Sam, Lena and Zed were added to the channel by Ada."
        );
        let removed = |who: &str| activity_text(&[entry(Verb::RemoveFromTeam, who, None)]);
        assert_eq!(removed("You"), "You were removed from the team.");
        assert_eq!(removed("Sam"), "Sam was removed from the team.");
    }

    #[test]
    fn name_lists_shorten_past_three() {
        let names = |n: usize| -> Vec<String> {
            ["A", "B", "C", "D", "E"][..n]
                .iter()
                .map(|name| name.to_string())
                .collect()
        };
        assert_eq!(name_list(&names(1)), "A");
        assert_eq!(name_list(&names(2)), "A and B");
        assert_eq!(name_list(&names(3)), "A, B and C");
        assert_eq!(name_list(&names(5)), "A, B and 3 others");
    }

    #[test]
    fn the_user_comes_first() {
        let joined = |who: &str| Activity {
            verb: Verb::JoinChannel,
            who: who.to_owned(),
            by: None,
        };
        assert_eq!(
            activity_text(&[joined("Ada"), joined("You")]),
            "You and Ada joined the channel."
        );
    }
}
