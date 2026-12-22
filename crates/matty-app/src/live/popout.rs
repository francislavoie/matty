//! Pop-out windows' side of sync (#222). A pop-out follows the same engine
//! as the main window through a [`Live::fork`]: a copy of what the window
//! knows so far, with its own change stream and nothing open. Each fork
//! opens its own channel or thread, so new posts, edits, reactions and
//! typing reach every window that shows them, over the one connection.
//!
//! The engine keeps one set of open channels and threads, so a window
//! that closes a channel must not stop it for another window still
//! showing it: [`OpenViews`] counts who holds each one open.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use matty_sync::{ChangeSet, Command};

use super::Live;

/// What a window holds open with the engine.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Held {
    Channel(String),
    Thread(String),
    /// A team's followed threads.
    ThreadList(String),
}

/// Which views (a [`Live`] and its forks, each with its own id) hold each
/// channel and thread open. Shared by a `Live` and every fork of it.
#[derive(Clone, Default)]
pub(crate) struct OpenViews {
    /// This view's id among those sharing `held`.
    me: u64,
    next: Rc<RefCell<u64>>,
    held: Rc<RefCell<HashMap<Held, HashSet<u64>>>>,
    /// The view the user last asked for something in; the first one, the
    /// main window's, until then.
    acted: Rc<Cell<u64>>,
    /// The posts this view changed ahead of the server's answer, with an
    /// edit's text.
    changed: RefCell<HashMap<String, Option<String>>>,
}

impl OpenViews {
    /// Another view over the same counts.
    fn fork(&self) -> Self {
        let mut next = self.next.borrow_mut();
        *next += 1;
        Self {
            me: *next,
            next: self.next.clone(),
            held: self.held.clone(),
            acted: self.acted.clone(),
            changed: RefCell::default(),
        }
    }

    /// Remembers that the user did something here, if `command` is not one
    /// that views send by themselves. One missing from this list only shows
    /// a refusal in another window.
    pub(super) fn acted(&self, command: &Command) {
        let changed = match command {
            Command::EditPost {
                post_id, message, ..
            } => Some((post_id, Some(message.clone()))),
            Command::DeletePost { post_id }
            | Command::HoldDelete { post_id, .. }
            | Command::SetPinned { post_id, .. }
            | Command::RemoveLinkPreview { post_id } => Some((post_id, None)),
            _ => None,
        };
        if let Some((post_id, text)) = changed {
            self.changed.borrow_mut().insert(post_id.clone(), text);
        }
        if !matches!(
            command,
            Command::OpenChannel { .. }
                | Command::CloseChannel { .. }
                | Command::OpenThread { .. }
                | Command::CloseThread { .. }
                | Command::OpenThreadList { .. }
                | Command::CloseThreadList { .. }
                | Command::LoadOlder { .. }
                | Command::LoadNewer { .. }
                | Command::LoadLatest { .. }
                | Command::LoadAround { .. }
                | Command::LoadOlderReplies { .. }
                | Command::LoadMoreThreads { .. }
                | Command::ViewChannel { .. }
                | Command::WatchUsers { .. }
                | Command::Peek { .. }
                | Command::Prefetch { .. }
                | Command::KeepPost { .. }
                | Command::CheckTerms { .. }
                | Command::ChannelMembers { .. }
                | Command::SuggestPeople { .. }
                | Command::ReadThread { .. }
                | Command::Typing { .. }
                | Command::Activity { .. }
                | Command::SaveDraft { .. }
                | Command::ForgetPost { .. }
                | Command::LoadImage { .. }
                | Command::LoadPicture { .. }
                | Command::LoadRemoteImage { .. }
                | Command::LoadLinkPreview { .. }
                | Command::LoadListing { .. }
                | Command::Roles { .. }
                | Command::TeamRoles
                | Command::TeamAdmins { .. }
                | Command::ProfileAttributes { .. }
                | Command::ContentFlagging { .. }
                | Command::App(_)
        ) {
            self.claim();
        }
    }

    /// Makes this the view that says what the server refuses next.
    fn claim(&self) {
        self.acted.set(self.me);
    }

    /// Whether this view says what the server refused. Every view hears of
    /// a failure, and exactly one says it: where the user acted.
    pub(super) fn speaks(&self) -> bool {
        self.acted.get() == self.me
    }

    /// Whether this view changed the post ahead of the server, with an
    /// edit's text; asked once, when the server refuses it.
    pub(super) fn take_changed(&self, post_id: &str) -> Option<Option<String>> {
        self.changed.borrow_mut().remove(post_id)
    }

    /// Holds what another view already opened.
    fn hold(&self, held: Held) {
        self.held
            .borrow_mut()
            .entry(held)
            .or_default()
            .insert(self.me);
    }

    /// The view closed: what it asked for is the main window's to say.
    fn left(&self) {
        if self.speaks() {
            self.acted.set(0);
        }
    }

    /// Whether `command` should reach the engine. Opening always does,
    /// which also republishes the snapshot for the window that asked; a
    /// close only once no other view holds the channel or thread open.
    pub(super) fn allows(&self, command: &Command) -> bool {
        let (held, open) = match command {
            Command::OpenChannel { channel_id } => (Held::Channel(channel_id.clone()), true),
            Command::CloseChannel { channel_id } => (Held::Channel(channel_id.clone()), false),
            Command::OpenThread { root_id } => (Held::Thread(root_id.clone()), true),
            Command::CloseThread { root_id } => (Held::Thread(root_id.clone()), false),
            Command::OpenThreadList { team_id } => (Held::ThreadList(team_id.clone()), true),
            Command::CloseThreadList { team_id } => (Held::ThreadList(team_id.clone()), false),
            _ => return true,
        };
        let mut all = self.held.borrow_mut();
        if open {
            all.entry(held).or_default().insert(self.me);
            return true;
        }
        let Some(holders) = all.get_mut(&held) else {
            return true;
        };
        holders.remove(&self.me);
        if holders.is_empty() {
            all.remove(&held);
            true
        } else {
            false
        }
    }
}

impl Live {
    /// A view over the same engine for a pop-out window: what this one
    /// knows (the sidebar, people, preferences, pictures), its own change
    /// stream from now on, and no channel, thread or listing open.
    pub fn fork(&self) -> (Self, async_channel::Receiver<ChangeSet>) {
        let changes = self.sync.subscribe();
        let fork = Self {
            sync: self.sync.clone(),
            team: self.team.clone(),
            teams: self.teams.clone(),
            server: self.server.clone(),
            sections: self.sections.clone(),
            channel_index: Default::default(),
            switcher_rows: Default::default(),
            early: None,
            recent: Vec::new(),
            #[cfg(test)]
            sent: Default::default(),
            presence: self.presence.clone(),
            last_active: self.last_active.clone(),
            attributes: self.attributes.clone(),
            asked_attributes: Default::default(),
            profile_attributes: self.profile_attributes,
            my_groups: self.my_groups.clone(),
            out_of_office: self.out_of_office,
            me: self.me.clone(),
            // The main window already asked about a status set by hand.
            manual_status: self.manual_status,
            auto_reset: self.auto_reset,
            reset_checked: true,
            prefs: self.prefs.clone(),
            notify_props: self.notify_props.clone(),
            users: self.users.clone(),
            open: None,
            posts: None,
            max_post_size: self.max_post_size,
            move_threads: self.move_threads.clone(),
            content_flagging: self.content_flagging,
            shared_channel_dms: self.shared_channel_dms,
            dms_within_team: self.dms_within_team,
            unshared: self.unshared.clone(),
            primary_team: self.primary_team.clone(),
            first_team: None,
            synced_profile: self.synced_profile,
            server_features: self.server_features,
            me_guest: self.me_guest,
            flagging: self.flagging.clone(),
            asked_flagging: self.asked_flagging.clone(),
            thread: None,
            recent_threads: Vec::new(),
            thread_pages: (false, false),
            thread_read_at: None,
            thread_looked_up: false,
            seen_thread: None,
            reply_roots: Arc::from([]),
            // The engine follows the list for as long as a view holds it.
            thread_list: self.thread_list.clone(),
            threads_choice: self.threads_choice,
            threads_on: self.threads_on,
            link_previews: self.link_previews,
            dm_limit: self.dm_limit,
            dm_limit_chosen: self.dm_limit_chosen,
            dm_limit_unset: self.dm_limit_unset,
            unread_section: self.unread_section,
            unread_section_chosen: self.unread_section_chosen,
            unread_section_default: self.unread_section_default,
            kept_unread: None,
            archived: self.archived.clone(),
            join_leave: self.join_leave,
            join_leave_chosen: self.join_leave_chosen,
            join_leave_default: self.join_leave_default,
            guest_tags: self.guest_tags,
            team_admins: self.team_admins.clone(),
            names: self.names,
            date_style: self.date_style,
            count_muted_wide: self.count_muted_wide,
            channel_words: self.channel_words.clone(),
            offline: self.offline,
            socket: self.socket.clone(),
            load_failed: self.load_failed,
            zone: self.zone.clone(),
            shown: None,
            unread_since: None,
            viewed_before: None,
            posts_failed: false,
            shown_unread: None,
            failed: Default::default(),
            queued: self.queued.clone(),
            outbox: self.outbox.clone(),
            channel: None,
            member: None,
            stats: None,
            known_stats: self.known_stats.clone(),
            members: None,
            extras: super::extras::Extras::fresh(),
            typing: Vec::new(),
            thread_typing: Vec::new(),
            channel_typing: HashMap::new(),
            ready: None,
            search: None,
            search_page: (0, false, false),
            search_files: Arc::from(Vec::new()),
            search_all_teams: false,
            channel_files: None,
            listing: None,
            saved: self.saved.clone(),
            uploads: HashMap::new(),
            thumbnails: self.thumbnails.clone(),
            asked_thumbnails: self.asked_thumbnails.clone(),
            missing_images: self.missing_images.clone(),
            originals: self.originals.clone(),
            copying: std::collections::HashSet::new(),
            roles: self.roles.clone(),
            asked_roles: self.asked_roles.clone(),
            team_roles: self.team_roles.clone(),
            asked_team_roles: self.asked_team_roles,
            site_name: self.site_name.clone(),
            channel_banners: self.channel_banners,
            remote_images: self.remote_images.clone(),
            full_images: self.full_images.clone(),
            avatars: self.avatars.clone(),
            emoji_images: self.emoji_images.clone(),
            team_icons: self.team_icons.clone(),
            custom_emoji: self.custom_emoji.clone(),
            channel_names: self.channel_names.clone(),
            views: self.views.fork(),
            interactive: Default::default(),
        };
        if let Some(team_id) = &fork.team {
            fork.views.hold(Held::ThreadList(team_id.clone()));
        }
        (fork, changes)
    }

    /// The pop-out closed: its channel, its thread and the team's Threads
    /// list stop, unless another window still shows them.
    pub fn close_view(&mut self) {
        self.views.left();
        if let Some(row) = self.open.take() {
            self.send(Command::CloseChannel {
                channel_id: row.id.to_string(),
            });
        }
        self.close_thread();
        if let Some(team_id) = self.team.take() {
            self.send(Command::CloseThreadList { team_id });
        }
    }

    /// The main window did what this one asked: a refusal shows here.
    pub fn claim_refusals(&self) {
        self.views.claim();
    }

    /// The shown team's channels, for `~` in a pop-out's composer.
    pub fn directory(&self) -> std::sync::Arc<[crate::sidebar::ChannelRow]> {
        self.shown_categories()
            .unwrap_or_default()
            .into_iter()
            .flat_map(|category| category.rows)
            .collect()
    }

    /// The channel this view shows, if any.
    pub fn open_channel_id(&self) -> Option<&str> {
        self.open.as_ref().map(|row| row.id.as_ref())
    }
}

#[cfg(test)]
impl Live {
    /// A live with team `t` and channel `c` in its sidebar, for tests
    /// elsewhere in the crate.
    pub(crate) fn with_channel_for_tests() -> Self {
        tests::with_sidebar()
    }
}

#[cfg(test)]
mod tests {
    use super::super::ChannelUpdate;
    use super::super::tests::{channel, live, section, team};
    use super::*;

    fn post(id: &str, channel_id: &str, message: &str) -> matty_api::models::Post {
        matty_api::models::Post {
            id: id.into(),
            channel_id: channel_id.into(),
            user_id: "someone".into(),
            message: message.into(),
            create_at: 1_700_000_000_000,
            ..Default::default()
        }
    }

    /// A live with team `t` and channel `c` in its sidebar.
    pub(super) fn with_sidebar() -> Live {
        let mut live = live();
        let _ = live.apply(&ChangeSet::Sidebar {
            team_id: "t".into(),
            sections: Arc::from([section("s", vec![channel("c", "O", 0, 0)])]),
        });
        let _ = live.apply(&ChangeSet::Unreads {
            teams: Arc::from([team("t")]),
        });
        live
    }

    fn appended(update: Option<ChannelUpdate>) -> Vec<String> {
        match update {
            Some(ChannelUpdate::Replace(model)) => {
                model.posts.iter().map(|p| p.body.to_string()).collect()
            }
            Some(ChannelUpdate::Patch { appended, .. }) => {
                appended.iter().map(|p| p.body.to_string()).collect()
            }
            None => Vec::new(),
        }
    }

    #[test]
    fn a_fork_knows_the_sidebar_and_both_views_get_new_posts() {
        let mut main = with_sidebar();
        let (mut popped, _changes) = main.fork();
        let row = popped.row("c").expect("the fork knows the sidebar");
        let _ = main.open(row.clone());
        let _ = popped.open(row);
        assert_eq!(popped.open_channel_id(), Some("c"));

        let first = ChangeSet::Posts {
            channel_id: "c".into(),
            posts: Arc::from([post("p1", "c", "hello")]),
        };
        assert_eq!(appended(main.apply(&first).channel), ["hello"]);
        assert_eq!(appended(popped.apply(&first).channel), ["hello"]);

        let second = ChangeSet::Posts {
            channel_id: "c".into(),
            posts: Arc::from([post("p1", "c", "hello"), post("p2", "c", "again")]),
        };
        assert_eq!(appended(main.apply(&second).channel), ["again"]);
        assert_eq!(appended(popped.apply(&second).channel), ["again"]);
    }

    /// A command's ephemeral reply stays at the bottom of the transcript
    /// while an older page comes in on top and the bound drops the newest
    /// post from the page: that post fell off the page, it was not deleted,
    /// in the main window and in a pop-out alike.
    #[test]
    fn a_kept_ephemeral_reply_does_not_make_a_dropped_post_deleted() {
        let mut main = with_sidebar();
        let (mut popped, _changes) = main.fork();
        let row = popped.row("c").expect("the fork knows the sidebar");
        let _ = main.open(row.clone());
        let _ = popped.open(row);
        let at = |id: &str, minute: i64| matty_api::models::Post {
            create_at: 1_700_000_000_000 + minute * 60_000,
            ..post(id, "c", id)
        };
        let page = |ids: &[(&str, i64)]| ChangeSet::Posts {
            channel_id: "c".into(),
            posts: ids.iter().map(|(id, minute)| at(id, *minute)).collect(),
        };
        let reply = ChangeSet::Ephemeral(Arc::new(matty_api::models::Post {
            kind: crate::interactive::EPHEMERAL.into(),
            user_id: "me".into(),
            ..at("e", 5)
        }));
        for (label, live) in [("main", &mut main), ("pop-out", &mut popped)] {
            let _ = live.apply(&page(&[("p2", 2), ("p3", 3), ("p4", 4)]));
            let _ = live.apply(&reply);
            let update = live
                .apply(&page(&[("p1", 1), ("p2", 2), ("p3", 3)]))
                .channel;
            let Some(ChannelUpdate::Patch {
                removed,
                deleted,
                prepended,
                ..
            }) = update
            else {
                panic!("{label}: patched");
            };
            assert!(deleted.is_empty(), "{label}: {deleted:?} shown as deleted");
            assert_eq!(removed, ["p4"], "{label}");
            assert_eq!(prepended.len(), 1, "{label}");
        }
    }

    #[test]
    fn a_channel_closes_only_when_no_window_holds_it() {
        let main = OpenViews::default();
        let popped = main.fork();
        let open = Command::OpenChannel {
            channel_id: "c".into(),
        };
        let close = Command::CloseChannel {
            channel_id: "c".into(),
        };
        assert!(main.allows(&open));
        assert!(popped.allows(&open));
        assert!(!main.allows(&close), "the pop-out still shows it");
        assert!(popped.allows(&close), "nobody shows it now");
        // Opening the same channel again counts once per view.
        assert!(main.allows(&open));
        assert!(main.allows(&open));
        assert!(main.allows(&close));
        // Other commands always pass.
        assert!(popped.allows(&Command::ShowCache));
    }

    #[test]
    fn closing_a_view_keeps_what_the_main_window_shows() {
        let mut main = with_sidebar();
        let (mut popped, _changes) = main.fork();
        let row = main.row("c").unwrap();
        let _ = main.open(row.clone());
        let _ = popped.open(row);
        popped.close_view();
        assert_eq!(popped.open_channel_id(), None);
        // The main window's close is the last one, so it reaches the engine.
        assert!(main.views.allows(&Command::CloseChannel {
            channel_id: "c".into()
        }));
    }
}
