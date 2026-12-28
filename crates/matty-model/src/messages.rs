//! What a message's place, type and edits mean for how a list shows it.

use crate::sidebar::SidebarChannel;
use matty_api::models::Post;

/// The type of a message that is deleted some time after it is read.
pub const BURN_ON_READ: &str = "burn_on_read";

/// Messages by one person this close together, in milliseconds, share one
/// header.
pub const GROUP_MS: i64 = 5 * 60 * 1000;

/// Whether a message made at `current` goes under the header of the same
/// person's message made at `previous`.
pub fn within_group(previous: i64, current: i64) -> bool {
    current >= previous && current.abs_diff(previous) <= GROUP_MS as u64
}

/// Where a burn-on-read message stands for the viewer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Burn {
    /// Not revealed yet: its words stay hidden.
    Concealed,
    /// Revealed: it burns for the viewer at this time, in milliseconds.
    Revealed {
        /// That time.
        expire_at: i64,
    },
    /// The viewer sent it.
    Mine,
}

impl Burn {
    /// Where `post` stands for the user `me`; `None` for any other message.
    pub fn of(post: &Post, me: &str) -> Option<Self> {
        let expire_at = post.metadata.expire_at;
        (post.kind == BURN_ON_READ).then_some(if post.user_id == me {
            Self::Mine
        } else if expire_at > 0 {
            Self::Revealed { expire_at }
        } else {
            Self::Concealed
        })
    }
}

/// `posts` with `changed` in place of the post it edits, or without it
/// once deleted; `None` when `posts` doesn't hold it. The listing's Follow
/// state, which edits don't carry, stays.
pub fn patched(posts: &[Post], changed: &Post) -> Option<Vec<Post>> {
    let at = posts.iter().position(|post| post.id == changed.id)?;
    let mut posts = posts.to_vec();
    if changed.delete_at == 0 {
        posts[at] = Post {
            is_following: posts[at].is_following,
            ..changed.clone()
        };
    } else {
        posts.remove(at);
    }
    Some(posts)
}

/// The address of a post on `server`, by the name of its `team`.
pub fn permalink(server: &str, team: &str, post_id: &str) -> String {
    format!("{}/{team}/pl/{post_id}", server.trim_end_matches('/'))
}

/// Where a channel is under its team's address, as in the web app's "Copy
/// Link": `channels/{name}`, `messages/@{user}` for a direct message and
/// `messages/{name}` for a group.
pub fn channel_path(channel: &SidebarChannel) -> String {
    match channel.kind.as_str() {
        "D" => format!("messages/@{}", channel.display_name),
        "G" => format!("messages/{}", channel.name),
        _ => format!("channels/{}", channel.name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_edit_keeps_the_follow_state_and_a_deletion_leaves_the_list() {
        let post = |message: &str| Post {
            id: "a".into(),
            message: message.into(),
            ..Post::default()
        };
        let listed = [Post {
            is_following: Some(true),
            ..post("one")
        }];
        let edited = patched(&listed, &post("two")).unwrap();
        assert_eq!(edited[0].message, "two");
        assert_eq!(edited[0].is_following, Some(true));
        let deleted = Post {
            delete_at: 1,
            ..post("two")
        };
        assert_eq!(patched(&listed, &deleted), Some(Vec::new()));
        assert_eq!(patched(&[], &post("two")), None);
    }

    #[test]
    fn a_header_holds_for_five_minutes() {
        assert!(within_group(1, 1 + GROUP_MS));
        assert!(!within_group(1, 2 + GROUP_MS));
        assert!(!within_group(2, 1));
    }
}
