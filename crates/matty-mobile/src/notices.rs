//! What the phone notifies about itself, while the app runs. Once it is
//! closed, only the server can tell the phone: docs/notifications.md.

use std::sync::Arc;

use matty_api::models::Preference;
use matty_model::choices::hides;
use matty_model::emoji;
use matty_model::notices::preview;
use matty_notify::{AppState, ChannelPrefs, Level, UserPrefs, decide, dnd_active};
use matty_sync::{Arrived, ChangeSet, Reacted};

use crate::api::rows::Notice;

/// What decides it, as an account's changes say.
#[derive(Default)]
pub struct Notices {
    me: String,
    user: Option<UserPrefs>,
    /// Whom and which words the user hid.
    preferences: Arc<[Preference]>,
    /// The user's status holds them, until this time if it ends by itself.
    held: Option<Option<i64>>,
}

impl Notices {
    /// Learns from a change.
    pub fn learn(&mut self, change: &ChangeSet) {
        match change {
            // Only the user's whole profile says what notifies them. Until it
            // comes, Mattermost's defaults do.
            ChangeSet::Me(user) if self.user.is_none() || !user.notify_props.is_empty() => {
                self.me.clone_from(&user.id);
                self.user = Some(UserPrefs::for_phones(
                    &user.username,
                    &user.first_name,
                    &user.notify_props,
                ));
            }
            ChangeSet::AccountPreferences(preferences) => {
                self.preferences = Arc::clone(preferences);
            }
            ChangeSet::Presence(statuses) => {
                if let Some(status) = statuses.iter().find(|status| status.user_id == self.me) {
                    self.held = matches!(status.status.as_str(), "dnd" | "ooo")
                        .then(|| Some(status.dnd_end_time).filter(|end| *end > 0));
                }
            }
            _ => {}
        }
    }

    fn is_held(&self) -> bool {
        let now = jiff::Timestamp::now().as_second();
        self.held.is_some_and(|end| dnd_active(end, now))
    }

    /// What to say about a message that came. Whether its conversation is on
    /// screen is for the app to see.
    pub fn arrived(&self, arrived: &Arrived) -> Option<Notice> {
        let post = &arrived.post;
        if hides(&self.preferences, &post.user_id, &post.message) {
            return None;
        }
        let app = AppState {
            me: self.me.clone(),
            dnd: self.is_held(),
            collapsed_threads: arrived.collapsed_threads,
            show_preview: true,
            ..AppState::default()
        };
        let channel = ChannelPrefs::for_phones(&arrived.channel_props);
        let event = arrived.event(&self.me);
        let said = decide(&event, self.user.as_ref()?, &channel, &app)?;
        let author = match event.author_label.as_str() {
            "" => &event.author_name,
            label => label,
        };
        // A direct message's title has the name.
        let words = said.body.strip_prefix(&format!("{author}: "));
        Some(Notice {
            author: words.map(|_| author.to_owned()).unwrap_or_default(),
            words: words.unwrap_or(&said.body).to_owned(),
            title: said.title,
            body: said.body,
            reply_to: match post.root_id.as_str() {
                "" => post.id.clone(),
                root => root.to_owned(),
            },
            channel_id: said.channel_id,
            post_id: said.post_id,
            // Without collapsed threads a reply is in its channel.
            root_id: match arrived.collapsed_threads {
                true => said.root_id,
                false => String::new(),
            },
        })
    }

    /// The same about a reaction by `name` to one of the user's messages.
    pub fn reacted(&self, reacted: &Reacted, name: &str, threads: bool) -> Option<Notice> {
        let Reacted { post, reaction, .. } = reacted;
        let channel = ChannelPrefs::for_phones(&reacted.channel_props);
        let level = channel.desktop.unwrap_or(self.user.as_ref()?.desktop);
        let hidden = hides(&self.preferences, &reaction.user_id, "");
        if hidden || channel.muted || level == Level::None || self.is_held() {
            return None;
        }
        let emoji = &reaction.emoji_name;
        let emoji = emoji::glyph(emoji).map_or_else(|| format!(":{emoji}:"), str::to_owned);
        let words = match preview(&post.message, post.file_ids.len()) {
            text if text.is_empty() => "Your message".to_owned(),
            text => text,
        };
        Some(Notice {
            title: format!("{name} reacted {emoji}"),
            body: words.clone(),
            author: String::new(),
            words,
            reply_to: String::new(),
            channel_id: post.channel_id.clone(),
            post_id: post.id.clone(),
            root_id: match threads {
                true => post.root_id.clone(),
                false => String::new(),
            },
        })
    }
}
