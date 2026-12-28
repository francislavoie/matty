//! What to suggest for the word being typed, and what to ask before a message
//! that notifies many people. The rules are `matty_model::mentions`.

use std::collections::HashSet;

use matty_api::models::User;
use matty_model::mentions::{self, ASK_ABOVE, CHANNEL_WIDE, PeopleAsk, PersistentAsk, Word};
use matty_model::{emoji, outgoing};
use matty_sync::{Command, Request};

use super::{Session, State, lock};
use crate::api::rows::{CoreEvent, SendPriority};
use crate::api::suggestions::{Correction, Question, Suggested, Suggestion, SuggestionMark};
use crate::text;

/// The most people and mentions together, as in the desktop app.
const LIMIT: usize = 8;

/// The most members a channel has for their names to be asked for.
const MOST_NAMES: i64 = 200;

/// A box that is typed in.
#[derive(Default)]
pub(super) struct Typed {
    /// Its text up to the cursor.
    before: String,
    /// The names of the emoji the user picks often.
    often: Vec<String>,
    /// Who the server found, and whether they are in the channel.
    people: PeopleAsk<(User, bool)>,
}

impl Session {
    pub fn suggestions_for(
        &self,
        channel_id: String,
        root_id: String,
        before: String,
        often: Vec<String>,
    ) -> Suggested {
        let mut state = lock(&self.state);
        let online = state.online && !state.demo;
        let team_id = state.team_of(&channel_id);
        let place = (channel_id, root_id);
        let word = Word::at_end(&before).map(|word| (word.trigger, word.query.to_owned()));
        let typed = state.typed.entry(place.clone()).or_default();
        typed.before = before;
        typed.often = often;
        let term = match &word {
            Some((trigger, query)) => typed.people.ask(*trigger, query),
            None => typed.people.ask(' ', ""),
        };
        let mut waiting = online && typed.people.waits();
        if let Some(term) = term.filter(|_| online) {
            state.sync.send(Request::SuggestPeople {
                term,
                team_id: Some(team_id.clone()),
                channel_id: Some(place.0.clone()),
            });
        }
        if matches!(word, Some(('@', _))) && online {
            state.ask_names(&place.0);
        }
        if matches!(word, Some(('~', _))) && online {
            let others = state.other_channels.entry(team_id.clone());
            let mut asked = true;
            waiting = others
                .or_insert_with(|| {
                    asked = false;
                    None
                })
                .is_none();
            if !asked {
                state.sync.send(Command::Browse { team_id });
            }
        }
        Suggested {
            rows: state.suggestions(&place),
            waiting,
        }
    }

    pub fn notifies_every(&self) -> Option<u32> {
        let state = lock(&self.state);
        let every = u32::try_from(state.gates.persistent_interval_minutes);
        state.persists().then_some(every.unwrap_or(u32::MAX))
    }

    pub fn ask_before_sending(
        &self,
        channel_id: &str,
        root_id: &str,
        text: &str,
        priority: Option<SendPriority>,
        files: i32,
        later: bool,
    ) -> Vec<Question> {
        let state = lock(&self.state);
        let secret = outgoing::mentions_secret(text).then(|| Question {
            title: "Send what looks like a secret?".into(),
            text: "Your message looks like it holds a private key or access token. \
                   Anyone in this conversation will be able to read it."
                .into(),
            send: Some("Send".into()),
            instead: None,
        });
        let slips = || {
            let no_file = (files == 0 && outgoing::mentions_attachment(text)).then(|| Question {
                title: "Send without a file?".into(),
                text: "Your message mentions an attachment, but nothing is attached.".into(),
                send: Some("Send anyway".into()),
                instead: None,
            });
            let again =
                (files == 0 && state.just_sent(channel_id, root_id, text)).then(|| Question {
                    title: "Send this again?".into(),
                    text: "You sent the same message here moments ago. Everyone it notifies \
                           would get it twice."
                        .into(),
                    send: Some("Send again".into()),
                    instead: None,
                });
            let mistyped = state.ask_mistyped(channel_id, text);
            no_file.into_iter().chain(again).chain(mistyped)
        };
        secret
            .into_iter()
            .chain((!later).then(slips).into_iter().flatten())
            .chain(state.ask_wide(channel_id, text, priority))
            .collect()
    }
}

impl State {
    /// The question about a message that notifies many people, or more than
    /// once.
    fn ask_wide(
        &self,
        channel_id: &str,
        text: &str,
        priority: Option<SendPriority>,
    ) -> Option<Question> {
        if priority.is_some_and(|priority| priority.persistent) && self.persists() {
            return Some(self.ask_persistent(channel_id, text));
        }
        if !self.gates.confirm_channel_wide {
            return None;
        }
        if mentions::mentions_channel_wide(text) && self.may(channel_id, "use_channel_mentions") {
            let members = self.members.get(channel_id).copied().unwrap_or(0);
            return (members > ASK_ABOVE as i64).then(|| Question {
                title: "Notify everyone in this channel?".into(),
                text: format!("@all, @channel and @here notify all {members} members."),
                send: Some("Send".into()),
                instead: None,
            });
        }
        if !self.may(channel_id, "use_group_mentions") {
            return None;
        }
        let (names, people) = mentions::groups_to_ask_about(text, &self.groups.live)?;
        Some(Question {
            title: match &names[..] {
                [name] => format!("Notify everyone in {name}?"),
                _ => "Notify everyone in these groups?".into(),
            },
            text: format!(
                "{people} people are in {}. Each of them in this channel gets a notification.",
                names.join(", ")
            ),
            send: Some("Send".into()),
            instead: None,
        })
    }

    /// The question about a mention that nearly names a member. It takes the
    /// whole list of them, so that nobody is taken for a slip.
    fn ask_mistyped(&self, channel_id: &str, text: &str) -> Option<Question> {
        let members = self.member_names.get(channel_id)?.as_ref()?;
        let members: Vec<&str> = members.iter().map(String::as_str).collect();
        let groups = self.groups.live.iter().map(|group| group.name.as_str());
        let others: Vec<&str> = groups
            .chain(self.users.values().map(|user| user.username.as_str()))
            .collect();
        let (typed, meant) = outgoing::mistyped_mention(text, &members, &others)?;
        Some(Question {
            title: format!("Did you mean @{meant}?"),
            text: format!(
                "Nobody in this channel is called @{typed}, so they wouldn’t be notified."
            ),
            send: Some("Send as written".into()),
            instead: Some(Correction {
                action: format!("Use @{meant}"),
                text: outgoing::fix_mention(text, &typed, &meant),
            }),
        })
    }

    /// Whether the user sent the same moments ago, or it is on its way.
    /// Short answers are often sent twice on purpose.
    fn just_sent(&self, channel_id: &str, root_id: &str, text: &str) -> bool {
        let text = text.trim();
        let posts = if root_id.is_empty() {
            self.posts.get(channel_id)
        } else {
            self.threads.get(root_id)
        };
        let failed = self.failed.get(channel_id);
        let since = jiff::Timestamp::now().as_millisecond() - outgoing::REPEAT_WINDOW_MS;
        text.chars().count() >= 4
            && posts.is_some_and(|posts| {
                posts.iter().any(|post| {
                    post.user_id == self.me.id
                        && post.root_id == root_id
                        && post.create_at > since
                        && post.message.trim() == text
                        // One that failed never arrived.
                        && !failed.is_some_and(|failed| failed.contains_key(&post.pending_post_id))
                })
            })
    }

    /// Asks once for the names of everyone in a channel, for
    /// [`Self::ask_mistyped`].
    fn ask_names(&mut self, channel_id: &str) {
        let few = 1..=MOST_NAMES;
        if self
            .members
            .get(channel_id)
            .is_some_and(|members| few.contains(members))
            && !self.member_names.contains_key(channel_id)
        {
            self.member_names.insert(channel_id.to_owned(), None);
            self.sync.send(Request::ChannelMembers {
                channel_id: channel_id.to_owned(),
            });
        }
    }

    fn ask_persistent(&self, channel_id: &str, text: &str) -> Question {
        let channel = self.channel(channel_id);
        let direct = channel.filter(|channel| channel.kind == "D");
        let max = self.gates.persistent_max_recipients;
        let (title, text) =
            match mentions::persistent_ask(text, direct.is_some(), max, &self.groups.live) {
                PersistentAsk::Confirm => {
                    let who = direct.map_or("Everyone you mention", |one| &one.display_name);
                    let often = match self.gates.persistent_interval_minutes {
                        1 => "minute".to_owned(),
                        minutes => format!("{minutes} minutes"),
                    };
                    return Question {
                        title: "Send and keep notifying?".into(),
                        text: format!(
                            "{who} is notified every {often} until they acknowledge it or reply."
                        ),
                        send: Some("Send".into()),
                        instead: None,
                    };
                }
                PersistentAsk::ChannelWide(mention) => (
                    format!("{mention} cannot keep notifying"),
                    "Mention the people it is for instead.".into(),
                ),
                PersistentAsk::TooFew => (
                    "Mention who it is for".into(),
                    "Only the people you mention are notified again.".into(),
                ),
                PersistentAsk::TooMany { max, count } => (
                    "Too many people".into(),
                    format!("It mentions {count} people, and can keep notifying {max} at most."),
                ),
            };
        Question {
            title,
            text,
            send: None,
            instead: None,
        }
    }

    /// Takes in who the server found for a name, and says what to show for it
    /// where it is still typed.
    pub(super) fn found_people(
        &mut self,
        channel_id: &str,
        term: &str,
        users: &[User],
        members: usize,
    ) -> Vec<CoreEvent> {
        let people = users.iter().cloned().enumerate();
        let people: Vec<_> = people.map(|(at, user)| (user, at < members)).collect();
        self.show_suggestions(|place, typed| {
            place.0 == channel_id && typed.people.answer(term, people.clone())
        })
    }

    /// The same for the other channels of a team.
    pub(super) fn found_channels(&mut self) -> Vec<CoreEvent> {
        self.show_suggestions(|_, typed| {
            Word::at_end(&typed.before).is_some_and(|word| word.trigger == '~')
        })
    }

    fn show_suggestions(
        &mut self,
        mut is_for: impl FnMut(&(String, String), &mut Typed) -> bool,
    ) -> Vec<CoreEvent> {
        let places: Vec<_> = self
            .typed
            .iter_mut()
            .filter_map(|(place, typed)| is_for(place, typed).then(|| place.clone()))
            .collect();
        places
            .into_iter()
            .map(|place| CoreEvent::Suggestions {
                rows: self.suggestions(&place),
                before: self.typed[&place].before.clone(),
                channel_id: place.0,
                root_id: place.1,
            })
            .collect()
    }

    fn suggestions(&mut self, place: &(String, String)) -> Vec<Suggestion> {
        let Some(typed) = self.typed.get(place) else {
            return Vec::new();
        };
        let Some(word) = Word::at_end(&typed.before) else {
            return Vec::new();
        };
        let query = word.query.to_lowercase();
        match word.trigger {
            '@' => {
                let mentions = self.wide_suggestions(&place.0, &query);
                let mut rows = self.people_suggestions(place, &query, LIMIT - mentions.len());
                rows.extend(mentions);
                rows
            }
            '~' => self.channel_suggestions(&place.0, &query),
            _ => self.emoji_suggestions(&query, &typed.often),
        }
    }

    /// Those who wrote in the thread, then the others in the channel, then the
    /// team's others, each once and the best match first.
    fn people_suggestions(
        &mut self,
        place: &(String, String),
        query: &str,
        limit: usize,
    ) -> Vec<Suggestion> {
        let (channel_id, root_id) = place;
        let Some(typed) = self.typed.get(place) else {
            return Vec::new();
        };
        let outside: HashSet<&str> = (typed.people.matches(query))
            .filter(|(_, inside)| !inside)
            .map(|(user, _)| user.id.as_str())
            .collect();
        let authors = |posts: Option<&std::sync::Arc<[matty_api::models::Post]>>| {
            let posts = posts.map_or(&[][..], |posts| posts);
            posts
                .iter()
                .filter(|post| !post.kind.starts_with("system_"))
                .filter_map(|post| self.users.get(&post.user_id))
                .collect::<Vec<&User>>()
        };
        let in_thread = authors(self.threads.get(root_id));
        let other = self
            .channel(channel_id)
            .and_then(|row| row.dm_user_id.as_ref());
        // Everyone in the made-up workspace is in its channels.
        let demo = self.users.values().filter(|_| self.demo);
        let mut seen = HashSet::new();
        let mut found: Vec<(bool, bool, u8, &User)> = (in_thread.iter().copied())
            .chain(authors(self.posts.get(channel_id)))
            .chain(other.and_then(|id| self.users.get(id)))
            .chain(demo)
            .chain(typed.people.matches(query).map(|(user, _)| user))
            .filter(|user| user.delete_at == 0 && user.id != self.me.id)
            .filter(|user| seen.insert(user.id.as_str()))
            .filter_map(|user| {
                let (shown, full) = (self.names.of(user), full_name(user));
                let names = [shown.as_str(), full.as_str()];
                let kind = mentions::person_match(query, &user.username, names, &user.position)?;
                let wrote = in_thread.iter().any(|author| author.id == user.id);
                Some((outside.contains(user.id.as_str()), !wrote, kind, user))
            })
            .collect();
        // The best matches are kept, and then those in the channel go first.
        found.sort_by_key(|(_, _, kind, _)| *kind);
        found.truncate(limit);
        found.sort_by_key(|(outside, elsewhere, _, _)| (*outside, *elsewhere));
        let not_here = match self.open.get(channel_id) {
            Some((channel, _)) if matches!(channel.kind.as_str(), "D" | "G") => {
                "Not in this conversation"
            }
            _ => "Not in this channel",
        };
        let rows: Vec<Suggestion> = found
            .into_iter()
            .map(|(outside, _, _, user)| {
                let value = format!("@{}", user.username);
                self.person_suggestion(user, value, if outside { not_here } else { "" })
            })
            .collect();
        self.ask_pictures(&rows);
        rows
    }

    /// Someone's row, with a `note` before their other name and job title.
    pub(super) fn person_suggestion(&self, user: &User, value: String, note: &str) -> Suggestion {
        let label = self.names.of(user);
        let who = if label == user.username {
            full_name(user)
        } else {
            format!("@{}", user.username)
        };
        let parts = [note, &who, user.position.trim()];
        let parts: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        Suggestion {
            value,
            label,
            detail: parts.join(" · "),
            mark: SuggestionMark::Person {
                user_id: user.id.clone(),
                presence: self.presence(&user.id, &user.username),
            },
        }
    }

    pub(super) fn ask_pictures(&mut self, rows: &[Suggestion]) {
        for row in rows {
            if let SuggestionMark::Person { user_id, .. } = &row.mark {
                self.ask_avatar(user_id);
            }
        }
    }

    /// The groups, then `@here`, `@channel` and `@all`, where they notify
    /// anyone.
    fn wide_suggestions(&self, channel_id: &str, query: &str) -> Vec<Suggestion> {
        let row = |name: &str, label: String, detail: &str| Suggestion {
            value: format!("@{name}"),
            label,
            detail: detail.to_owned(),
            mark: SuggestionMark::Group,
        };
        let mut rows = Vec::new();
        if self.may(channel_id, "use_group_mentions") {
            let groups = mentions::matching_groups(&self.groups.live, query, 3);
            rows.extend(groups.into_iter().map(|group| {
                let handle = format!("@{}", group.name);
                if group.display_name.is_empty() {
                    row(&group.name, handle, "")
                } else {
                    row(&group.name, group.display_name.clone(), &handle)
                }
            }));
        }
        let shared = self
            .channel(channel_id)
            .is_none_or(|channel| matches!(channel.kind.as_str(), "O" | "P"));
        if shared && self.may(channel_id, "use_channel_mentions") {
            let names = CHANNEL_WIDE.iter().filter(|name| name.starts_with(query));
            rows.extend(names.map(|name| {
                let who = if *name == "here" {
                    "Everyone online here"
                } else {
                    "Everyone in the channel"
                };
                row(name, format!("@{name}"), who)
            }));
        }
        rows
    }

    /// The user's channels, then the team's other public ones.
    fn channel_suggestions(&self, channel_id: &str, query: &str) -> Vec<Suggestion> {
        let team = self.team_of(channel_id);
        let row = |name: &str, handle: &str, private: bool, joined: bool| Suggestion {
            value: format!("~{handle}"),
            label: name.to_owned(),
            detail: if joined {
                format!("~{handle}")
            } else {
                format!("Not joined · ~{handle}")
            },
            mark: SuggestionMark::Channel { private },
        };
        let mine: Vec<_> = (self.sidebars.get(&team).into_iter())
            .flat_map(|sections| sections.iter())
            .flat_map(|section| &section.channels)
            .filter(|channel| matches!(channel.kind.as_str(), "O" | "P"))
            .collect();
        let fits = |name: &str, handle: &str| mentions::channel_matches(query, name, Some(handle));
        let mut rows: Vec<Suggestion> = mine
            .iter()
            .filter(|channel| {
                let own = self.choices.own_name(&channel.id);
                own.is_some_and(|name| fits(name, &channel.name))
                    || fits(&channel.display_name, &channel.name)
            })
            .take(LIMIT)
            .map(|channel| {
                let private = channel.kind == "P";
                let own = self.choices.own_name(&channel.id);
                let name = own.unwrap_or(&channel.display_name);
                row(name, &channel.name, private, true)
            })
            .collect();
        let room = LIMIT.saturating_sub(rows.len()).max(3);
        let others = self.other_channels.get(&team).and_then(Option::as_ref);
        rows.extend(
            others
                .into_iter()
                .flatten()
                .filter(|(_, handle)| mine.iter().all(|channel| channel.name != *handle))
                .filter(|(name, handle)| fits(name, handle))
                .take(room)
                .map(|(name, handle)| row(name, handle, false, false)),
        );
        rows
    }

    fn emoji_suggestions(&self, query: &str, often: &[String]) -> Vec<Suggestion> {
        let custom = self.custom_emoji.values().map(String::as_str);
        let names = emoji::entries().iter().map(|entry| entry.names.as_slice());
        let known = |name: &&str| {
            text::emoji(name).is_some() || self.custom_emoji.values().any(|own| own == name)
        };
        let often = often.iter().map(String::as_str).filter(known);
        mentions::matching_emoji(query, LIMIT, often, names, custom)
            .into_iter()
            .map(|name| {
                let emoji = text::emoji(name).unwrap_or_default().to_owned();
                let code = format!(":{name}:");
                Suggestion {
                    value: if emoji.is_empty() {
                        code.clone()
                    } else {
                        emoji.clone()
                    },
                    label: code,
                    detail: String::new(),
                    mark: SuggestionMark::Emoji {
                        name: name.to_owned(),
                        emoji,
                    },
                }
            })
            .collect()
    }
}

pub(super) fn full_name(user: &User) -> String {
    format!("{} {}", user.first_name, user.last_name)
        .trim()
        .to_owned()
}
