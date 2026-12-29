//! What tests see of the open workspace, and how they stand in for the engine.

use matty_api::models::Post;
use matty_sync::ChangeSet;

use super::{Mentioned, Session, lock};
use crate::api::rows::CoreEvent;

impl Session {
    /// What the app is sent once the engine reports `change`.
    pub fn apply(&self, change: ChangeSet) -> Vec<CoreEvent> {
        self.take(vec![change])
    }

    /// The same for changes that came at once.
    pub fn take(&self, burst: Vec<ChangeSet>) -> Vec<CoreEvent> {
        let mut state = lock(&self.state);
        // The engine only reports the messages of what was opened.
        for change in &burst {
            match change {
                ChangeSet::Posts { channel_id, .. } => state.opened.insert(channel_id.clone()),
                ChangeSet::Thread { root_id, .. } => state.opened.insert(root_id.clone()),
                _ => false,
            };
        }
        let events = state.apply(burst);
        drop(state);
        events.iter().for_each(crate::tests::keep);
        events
    }

    /// The same for what the engine still had on its way for a conversation
    /// that is not open any more.
    pub fn take_late(&self, change: ChangeSet) -> Vec<CoreEvent> {
        lock(&self.state).apply(vec![change])
    }

    /// What the engine reports from now on.
    pub fn reports(&self) -> async_channel::Receiver<ChangeSet> {
        self.sync.subscribe()
    }

    /// The account's.
    pub fn key(&self) -> String {
        self.key.clone()
    }

    pub fn team(&self) -> String {
        lock(&self.state).team.clone()
    }

    pub fn forget_mentions(&self) {
        let mut state = lock(&self.state);
        state.mentions = Mentioned::default();
        state.sent.clear();
    }

    /// As if a search had found `posts`.
    pub fn find(&self, posts: &[Post]) {
        lock(&self.state).found.posts = posts.to_vec();
    }

    /// How many texts are kept as they were read.
    pub fn kept_texts(&self) -> usize {
        let state = lock(&self.state);
        let drawn = state.drawn.borrow();
        drawn.values().map(Vec::len).sum()
    }

    /// Whether the text of `post` is kept as it was read.
    pub fn keeps(&self, post: &Post) -> bool {
        let state = lock(&self.state);
        let drawn = state.drawn.borrow();
        let texts = drawn.get(&post.id);
        texts.is_some_and(|texts| texts.iter().any(|drawn| drawn.text == post.message))
    }
}
