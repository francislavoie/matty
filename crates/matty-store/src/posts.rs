//! Posts, threads, reactions, files, drafts and sync cursors.
//!
//! Posts come back as [`Post`] with `metadata.reactions` and `metadata.files`
//! filled from their own tables, which are the source of truth once stored:
//! `reaction_added` and friends change the tables, not the post's JSON.

use std::collections::{HashMap, HashSet};

use matty_api::models::{Draft, FileInfo, Post, PostMetadata, Reaction, UserThread};
use matty_model::threads::ThreadSummary;
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use crate::{Result, json};

/// The local clock in ms, for `touched_at`.
pub fn now_ms() -> i64 {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

fn from_json<T: serde::de::DeserializeOwned + Default>(text: &str) -> T {
    serde_json::from_str(text).unwrap_or_default()
}

/// Marks a channel as just viewed, so eviction trims its history last. Its
/// newest post carries the time for the channel.
pub fn touch_channel(conn: &Connection, channel_id: &str) -> Result<()> {
    conn.prepare_cached(
        "UPDATE posts SET touched_at = ?2 WHERE id =
             (SELECT id FROM posts WHERE channel_id = ?1 ORDER BY create_at DESC LIMIT 1)",
    )?
    .execute(params![channel_id, now_ms()])?;
    Ok(())
}

/// How far this computer's clock may be ahead of the server's for a fetched
/// post to still be the send that waits here with the same text.
pub const CLOCK_AHEAD_MS: i64 = 5 * 60 * 1000;

/// Inserts or updates posts in one go, with their reactions and files.
///
/// A post that carries a `pending_post_id` replaces the optimistic row with
/// that id (see [`replace_pending`]), whichever of the REST response or the
/// WebSocket `posted` event arrives first, so a send never shows twice. A
/// server post without one, as a channel fetch returns it, takes the place of
/// the oldest optimistic row it matches: same channel, author, thread and
/// text, and not written before it.
/// Reactions and files are taken from `metadata` and replace what was stored
/// for the post. The channel's `since` cursor stays where it is: see
/// [`note_seen`]. Call inside a transaction for batches.
pub fn insert_posts(conn: &Connection, posts: &[Post]) -> Result<()> {
    // State the partial index predicate explicitly. The caller only binds nonempty ids.
    let mut drop_pending = conn.prepare_cached(
        "DELETE FROM posts WHERE id != ?2
         AND (id = ?1 OR (pending_post_id != '' AND pending_post_id = ?1))",
    )?;
    let mut upsert = conn.prepare_cached(
        "INSERT INTO posts (id, channel_id, user_id, root_id, create_at, update_at, edit_at,
             delete_at, kind, message, reply_count, is_pinned, pending_post_id, props, metadata,
             touched_at, last_reply_at, participants, is_following, remote_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
             ?18, ?19, ?20)
         ON CONFLICT (id) DO UPDATE SET
             channel_id = excluded.channel_id, user_id = excluded.user_id,
             root_id = excluded.root_id, create_at = excluded.create_at,
             update_at = excluded.update_at, edit_at = excluded.edit_at,
             delete_at = excluded.delete_at, kind = excluded.kind,
             message = excluded.message, reply_count = excluded.reply_count,
             is_pinned = excluded.is_pinned, pending_post_id = excluded.pending_post_id,
             props = excluded.props, metadata = excluded.metadata,
             touched_at = excluded.touched_at, remote_id = excluded.remote_id,
             -- Only collapsed-threads fetches carry these; others keep them.
             last_reply_at = MAX(last_reply_at, excluded.last_reply_at),
             participants = CASE WHEN excluded.participants = '[]' THEN participants
                 ELSE excluded.participants END,
             is_following = COALESCE(excluded.is_following, is_following)
         -- An older answer that arrives late does not undo an edit or a
         -- delete. One not sent yet has this computer's time, not the server's.
         -- The server does not always say when it deleted a post, so one at
         -- the same version does not bring it back.
         WHERE excluded.update_at > MAX(posts.update_at, posts.delete_at)
             OR (excluded.update_at = MAX(posts.update_at, posts.delete_at)
                 AND (posts.delete_at = 0 OR excluded.delete_at != 0))
             -- A restored post keeps the time it was deleted as its version. A
             -- copy from before the delete is older than that.
             OR excluded.update_at = posts.delete_at
             OR posts.id = posts.pending_post_id",
    )?;
    let now = now_ms();
    let mut clear_reactions = conn.prepare_cached("DELETE FROM reactions WHERE post_id = ?1")?;
    let mut clear_files = conn.prepare_cached("DELETE FROM files WHERE post_id = ?1")?;
    let mut optimistic = conn.prepare_cached(
        "SELECT id FROM posts
         WHERE id = pending_post_id AND channel_id = ?1 AND user_id = ?2 AND root_id = ?3
             AND message = ?4 AND create_at <= ?6
             AND NOT EXISTS (SELECT 1 FROM posts WHERE id = ?5)
         ORDER BY create_at, rowid LIMIT 1",
    )?;
    for post in posts {
        let matched = if post.pending_post_id.is_empty() && post.delete_at == 0 {
            optimistic
                .query_row(
                    params![
                        post.channel_id,
                        post.user_id,
                        post.root_id,
                        post.message,
                        post.id,
                        post.create_at.saturating_add(CLOCK_AHEAD_MS)
                    ],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
        } else {
            None
        };
        let pending = matched.as_deref().unwrap_or(&post.pending_post_id);
        if !pending.is_empty() {
            drop_pending.execute(params![pending, post.id])?;
        }
        // Reactions and files live in their tables; keep the rest of metadata.
        let rest = PostMetadata {
            reactions: Vec::new(),
            files: Vec::new(),
            ..post.metadata.clone()
        };
        let stored = upsert.execute(params![
            post.id,
            post.channel_id,
            post.user_id,
            post.root_id,
            post.create_at,
            post.update_at,
            post.edit_at,
            post.delete_at,
            post.kind,
            post.message,
            post.reply_count,
            post.is_pinned,
            pending,
            json(&post.props),
            json(&rest),
            now,
            post.last_reply_at,
            id_list(post.participants.iter().map(|user| user.id.as_str())),
            post.is_following,
            post.remote_id
        ])?;
        if stored == 0 {
            continue;
        }
        clear_reactions.execute([&post.id])?;
        clear_files.execute([&post.id])?;
        if post.delete_at == 0 {
            for reaction in &post.metadata.reactions {
                add_reaction(conn, reaction)?;
            }
            upsert_files(conn, &post.metadata.files)?;
        }
    }
    Ok(())
}

/// Swaps the optimistic row `pending_post_id` for the server's `post`. The
/// stored row is updated in place and keeps its place in the channel: the
/// server's `create_at` is the moment it accepted the send, at or just after
/// the local one, so nothing else sorts between them.
pub fn replace_pending(conn: &Connection, pending_post_id: &str, post: &Post) -> Result<()> {
    let post = Post {
        pending_post_id: pending_post_id.to_owned(),
        ..post.clone()
    };
    if post.id == pending_post_id {
        return insert_posts(conn, &[post]);
    }
    // Rename the optimistic row first so it keeps its rowid, unless the server
    // row already arrived (the WebSocket beat the REST response).
    if !exists(conn, &post.id)? {
        // Reactions point at the old id; the server's post brings its own.
        conn.execute(
            "DELETE FROM reactions WHERE post_id = ?1",
            [pending_post_id],
        )?;
        // Its time was this computer's, which can be ahead of the server's.
        conn.execute(
            "UPDATE posts SET id = ?2, update_at = 0 WHERE id = ?1",
            params![pending_post_id, post.id],
        )?;
    }
    insert_posts(conn, &[post])
}

/// The server's post for the send `pending_post_id`, when a fetch brought it
/// before the send's own answer.
pub fn sent_as(conn: &Connection, pending_post_id: &str) -> Result<Option<Post>> {
    let id: Option<String> = conn
        .prepare_cached(
            "SELECT id FROM posts WHERE pending_post_id != '' AND pending_post_id = ?1
             AND id != pending_post_id AND delete_at = 0",
        )?
        .query_row([pending_post_id], |row| row.get(0))
        .optional()?;
    id.map_or(Ok(None), |id| post(conn, &id))
}

/// The server's posts in a channel that are known to be other sends of this
/// computer.
pub fn other_sends(conn: &Connection, channel_id: &str, since: i64) -> Result<Vec<String>> {
    conn.prepare_cached(
        "SELECT id FROM posts WHERE channel_id = ?1 AND create_at >= ?2
         AND pending_post_id != '' AND id != pending_post_id",
    )?
    .query_map(params![channel_id, since], |row| row.get(0))?
    .collect::<rusqlite::Result<_>>()
    .map_err(Into::into)
}

/// Marks a deleted root's cached replies and its thread deleted too, as the
/// server deletes them with it: the thread leaves the Threads list and its
/// unread counts. A reply still in the outbox stays: the server never had
/// it, and its text is the user's to take back.
pub fn mark_replies_deleted(conn: &Connection, root_id: &str, delete_at: i64) -> Result<()> {
    const REPLIES: &str = "root_id = ?1 AND delete_at = 0
         AND id NOT IN (SELECT pending_post_id FROM outbox)";
    conn.execute(
        "UPDATE threads SET delete_at = ?2 WHERE id = ?1 AND delete_at = 0",
        params![root_id, delete_at.max(1)],
    )?;
    for table in ["reactions", "files"] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE post_id IN (SELECT id FROM posts WHERE {REPLIES})"),
            [root_id],
        )?;
    }
    conn.execute(
        &format!(
            "UPDATE posts SET delete_at = ?2, message = '', props = '{{}}', metadata = '{{}}'
             WHERE {REPLIES}"
        ),
        params![root_id, delete_at.max(1)],
    )?;
    Ok(())
}

/// Marks a post deleted (`post_deleted`), clearing its text, reactions and
/// files. It stays so a `since` catch-up does not bring it back.
pub fn mark_deleted(conn: &Connection, post_id: &str, delete_at: i64) -> Result<()> {
    conn.execute(
        "UPDATE posts SET delete_at = ?2, message = '', props = '{}', metadata = '{}'
         WHERE id = ?1",
        params![post_id, delete_at.max(1)],
    )?;
    // Thread IDs are root post IDs. The list and team badges both filter
    // on the thread's own deletion time, even after its post was evicted.
    conn.execute(
        "UPDATE threads SET delete_at = ?2 WHERE id = ?1 AND delete_at = 0",
        params![post_id, delete_at.max(1)],
    )?;
    conn.execute("DELETE FROM reactions WHERE post_id = ?1", [post_id])?;
    conn.execute("DELETE FROM files WHERE post_id = ?1", [post_id])?;
    Ok(())
}

/// Which slice of a channel to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    /// The newest posts.
    Latest,
    /// Posts created strictly before this time, newest first, for scrolling up.
    Before(i64),
    /// Posts created strictly after this time, oldest first, for scrolling down.
    After(i64),
    /// Posts created from the first time to the second, both included,
    /// oldest first: a stretch of history away from the newest posts.
    Between(i64, i64),
}

impl Window {
    /// The slice as SQL: its condition on `create_at`, the order that puts
    /// the posts nearest its fixed end first, and the condition's `?3` and
    /// `?4`. Each condition names both, so every slice binds the same.
    fn bounds(self) -> (&'static str, &'static str, i64, i64) {
        match self {
            Self::Latest => ("?3 = ?4", "DESC", 0, 0),
            Self::Before(time) => ("create_at < ?3 AND ?4 = 0", "DESC", time, 0),
            Self::After(time) => ("create_at > ?3 AND ?4 = 0", "ASC", time, 0),
            Self::Between(from, to) => ("create_at >= ?3 AND create_at <= ?4", "ASC", from, to),
        }
    }
}

/// A `LIMIT` as SQLite takes it.
fn sql_limit(limit: usize) -> i64 {
    i64::try_from(limit).unwrap_or(i64::MAX)
}

/// Ids as the JSON array `json_each` reads.
fn id_list<'a>(ids: impl IntoIterator<Item = &'a str>) -> String {
    json(&ids.into_iter().collect::<Vec<_>>())
}

const POST_COLUMNS: &str = "id, channel_id, user_id, root_id, create_at, update_at, edit_at,
    delete_at, kind, message, reply_count, is_pinned, pending_post_id, props, metadata,
    last_reply_at, participants, is_following, remote_id";

/// Users that carry only an id, as a post's `participants` do when the
/// server is not asked for the extended form.
fn id_users(ids: Vec<String>) -> Vec<matty_api::models::User> {
    ids.into_iter()
        .map(|id| matty_api::models::User {
            id,
            ..Default::default()
        })
        .collect()
}

fn post_from_row(row: &Row<'_>) -> rusqlite::Result<Post> {
    let props: String = row.get(13)?;
    let metadata: String = row.get(14)?;
    Ok(Post {
        id: row.get(0)?,
        channel_id: row.get(1)?,
        user_id: row.get(2)?,
        root_id: row.get(3)?,
        create_at: row.get(4)?,
        update_at: row.get(5)?,
        edit_at: row.get(6)?,
        delete_at: row.get(7)?,
        kind: row.get(8)?,
        message: row.get(9)?,
        reply_count: row.get(10)?,
        is_pinned: row.get(11)?,
        pending_post_id: row.get(12)?,
        props: from_json(&props),
        metadata: from_json(&metadata),
        last_reply_at: row.get(15)?,
        participants: id_users(from_json(&row.get::<_, String>(16)?)),
        is_following: row.get(17)?,
        remote_id: row.get(18)?,
        ..Post::default()
    })
}

/// A row of `post_id, user_id, emoji_name, create_at`.
fn reaction_from_row(row: &Row<'_>) -> rusqlite::Result<Reaction> {
    Ok(Reaction {
        post_id: row.get(0)?,
        user_id: row.get(1)?,
        emoji_name: row.get(2)?,
        create_at: row.get(3)?,
    })
}

/// Fills `metadata.reactions` and `metadata.files` for `posts` with one query
/// per table.
fn attach(conn: &Connection, posts: &mut [Post]) -> Result<()> {
    if posts.is_empty() {
        return Ok(());
    }
    let ids = id_list(posts.iter().map(|p| p.id.as_str()));
    let index: HashMap<String, usize> = posts
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.clone(), i))
        .collect();
    let mut reactions = conn.prepare_cached(
        "SELECT post_id, user_id, emoji_name, create_at FROM reactions
         WHERE post_id IN (SELECT value FROM json_each(?1))
         ORDER BY create_at, user_id, emoji_name",
    )?;
    let mut rows = reactions.query([&ids])?;
    while let Some(row) = rows.next()? {
        let reaction = reaction_from_row(row)?;
        if let Some(&i) = index.get(&reaction.post_id) {
            posts[i].metadata.reactions.push(reaction);
        }
    }
    let mut files = conn.prepare_cached(&format!(
        "SELECT {FILE_COLUMNS} FROM files
         WHERE post_id IN (SELECT value FROM json_each(?1)) AND delete_at = 0
         ORDER BY create_at, id"
    ))?;
    let mut rows = files.query([&ids])?;
    while let Some(row) = rows.next()? {
        let file = file_from_row(row)?;
        if let Some(&i) = index.get(&file.post_id) {
            posts[i].metadata.files.push(file);
        }
    }
    Ok(())
}

/// Up to `limit` live posts of a channel in `create_at` order (oldest first),
/// with their reactions and files. With `roots_only`, replies are left out
/// (the channel view under Collapsed Reply Threads).
pub fn posts_window(
    conn: &Connection,
    channel_id: &str,
    window: Window,
    limit: usize,
    roots_only: bool,
) -> Result<Vec<Post>> {
    let (bound, order, from, to) = window.bounds();
    let roots = if roots_only { "AND root_id = ''" } else { "" };
    let sql = format!(
        "SELECT {POST_COLUMNS} FROM posts
         WHERE channel_id = ?1 AND delete_at = 0 {roots} AND {bound}
         ORDER BY create_at {order}, id {order} LIMIT ?2"
    );
    let mut statement = conn.prepare_cached(&sql)?;
    let mut posts: Vec<Post> = statement
        .query_map(
            params![channel_id, sql_limit(limit), from, to],
            post_from_row,
        )?
        .collect::<rusqlite::Result<_>>()?;
    if order == "DESC" {
        posts.reverse();
    }
    attach(conn, &mut posts)?;
    with_followed_threads(conn, &mut posts)?;
    Ok(posts)
}

/// Fills in, for the roots among `posts`, whether the user follows their
/// thread and who replied, as the cache's thread records know them: a
/// search or a listing from the server leaves those out. `thread_*` events
/// keep those records current, so a followed root's reply footer reads them.
pub fn with_followed_threads(conn: &Connection, posts: &mut [Post]) -> Result<()> {
    let mut roots: Vec<&mut Post> = posts
        .iter_mut()
        .filter(|post| post.root_id.is_empty() && post.reply_count > 0)
        .collect();
    if roots.is_empty() {
        return Ok(());
    }
    let ids = id_list(roots.iter().map(|post| post.id.as_str()));
    let mut statement = conn.prepare_cached(
        "SELECT id, is_following, participants, last_reply_at FROM threads
         WHERE id IN (SELECT value FROM json_each(?1))",
    )?;
    let found: HashMap<String, (bool, String, i64)> = statement
        .query_map([ids], |row| {
            Ok((row.get(0)?, (row.get(1)?, row.get(2)?, row.get(3)?)))
        })?
        .collect::<rusqlite::Result<_>>()?;
    for post in &mut roots {
        let Some((following, participants, last_reply_at)) = found.get(&post.id) else {
            continue;
        };
        post.is_following = Some(*following);
        let participants: Vec<String> = from_json(participants);
        if !participants.is_empty() {
            post.participants = id_users(participants);
        }
        post.last_reply_at = post.last_reply_at.max(*last_reply_at);
    }
    Ok(())
}

/// One post with its reactions and files, deleted or not.
pub fn post(conn: &Connection, post_id: &str) -> Result<Option<Post>> {
    Ok(posts_where(conn, "id = ?1", post_id)?.pop())
}

/// Whether a cached post row exists for `post_id` (deleted or not).
pub fn exists(conn: &Connection, post_id: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM posts WHERE id = ?1)")?
        .query_row([post_id], |row| row.get(0))?)
}

/// Cached posts matching `ids` (deleted or not), with reactions and files.
pub fn posts_by_ids(conn: &Connection, ids: &[&str]) -> Result<Vec<Post>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    posts_where(conn, "id IN (SELECT value FROM json_each(?1))", &json(&ids))
}

/// The newest live cached reply in each of the threads `root_ids`, in no
/// particular order.
pub fn newest_replies(conn: &Connection, root_ids: &[&str]) -> Result<Vec<Post>> {
    if root_ids.is_empty() {
        return Ok(Vec::new());
    }
    let newest = "id IN (SELECT (SELECT id FROM posts
                                 WHERE root_id = value AND delete_at = 0
                                 ORDER BY create_at DESC, id DESC LIMIT 1)
                         FROM json_each(?1))";
    posts_where(conn, newest, &json(&root_ids))
}

/// The newest live cached message in each of `channel_ids`, in no
/// particular order; with `roots_only`, replies do not count.
pub fn newest_in_channels(
    conn: &Connection,
    channel_ids: &[&str],
    roots_only: bool,
) -> Result<Vec<Post>> {
    if channel_ids.is_empty() {
        return Ok(Vec::new());
    }
    let roots = if roots_only { "AND root_id = ''" } else { "" };
    let newest = format!(
        "id IN (SELECT (SELECT id FROM posts
                        WHERE channel_id = value AND delete_at = 0 {roots}
                        ORDER BY create_at DESC, id DESC LIMIT 1)
                FROM json_each(?1))"
    );
    posts_where(conn, &newest, &json(&channel_ids))
}

/// Cached posts that meet `condition`, SQL that `?1` belongs to, with
/// reactions and files.
fn posts_where(conn: &Connection, condition: &str, arg: &str) -> Result<Vec<Post>> {
    let mut posts: Vec<Post> = conn
        .prepare_cached(&format!(
            "SELECT {POST_COLUMNS} FROM posts WHERE {condition}"
        ))?
        .query_map([arg], post_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    attach(conn, &mut posts)?;
    Ok(posts)
}

/// Which of `ids` already exist in `posts` (deleted or not).
pub fn existing_ids(conn: &Connection, ids: &[&str]) -> Result<HashSet<String>> {
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let mut statement =
        conn.prepare_cached("SELECT id FROM posts WHERE id IN (SELECT value FROM json_each(?1))")?;
    let found = statement
        .query_map([json(&ids)], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(found)
}

/// Counts live posts in `channel_id` strictly newer than `after`.
pub fn count_after(
    conn: &Connection,
    channel_id: &str,
    after: i64,
    roots_only: bool,
) -> Result<usize> {
    let roots = if roots_only { "AND root_id = ''" } else { "" };
    let sql = format!(
        "SELECT COUNT(*) FROM posts
         WHERE channel_id = ?1 AND delete_at = 0 {roots} AND create_at > ?2"
    );
    let count: i64 = conn
        .prepare_cached(&sql)?
        .query_row(params![channel_id, after], |row| row.get(0))?;
    Ok(usize::try_from(count).unwrap_or(0))
}

/// Lightweight `create_at` index matching [`posts_window`] ordering and
/// optional post-`LIMIT` `floor` filtering without loading bodies or metadata.
pub fn window_index(
    conn: &Connection,
    channel_id: &str,
    window: Window,
    limit: usize,
    floor: Option<i64>,
    roots_only: bool,
) -> Result<Vec<i64>> {
    let roots = if roots_only { "AND root_id = ''" } else { "" };
    let (bound, order, from, to) = window.bounds();
    let mut statement = conn.prepare_cached(&format!(
        "SELECT create_at FROM (
             SELECT create_at, id FROM posts
             WHERE channel_id = ?1 AND delete_at = 0 {roots} AND {bound}
             ORDER BY create_at {order}, id {order} LIMIT ?2
         ) WHERE create_at > ?5 ORDER BY create_at, id"
    ))?;
    let floor = floor.unwrap_or(i64::MIN);
    let timestamps = statement
        .query_map(
            params![channel_id, sql_limit(limit), from, to, floor],
            |row| row.get(0),
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(timestamps)
}

/// A thread: the root then its live replies, oldest first, with reactions and
/// files. Without the root cached, only the replies that are.
pub fn thread(conn: &Connection, root_id: &str) -> Result<Vec<Post>> {
    let live = "(id = ?1 OR root_id = ?1) AND delete_at = 0
         ORDER BY root_id != '', create_at, id";
    let mut posts = posts_where(conn, live, root_id)?;
    // The root's Follow state, as the Threads list knows it.
    if posts.first().is_some_and(|first| first.id == root_id) {
        with_followed_threads(conn, &mut posts[..1])?;
    }
    Ok(posts)
}

/// A channel's live pinned posts as cached, with reactions and files, in
/// no particular order: the Pinned pane offline (#163).
pub fn pinned(conn: &Connection, channel_id: &str) -> Result<Vec<Post>> {
    // Predicate matches the `posts_pinned` partial index verbatim.
    let pinned = "channel_id = ?1 AND is_pinned != 0 AND delete_at = 0";
    posts_where(conn, pinned, channel_id)
}

/// What [`find`] knows of a post before it is loaded whole.
pub struct Scanned<'a> {
    /// The channel it is in.
    pub channel_id: &'a str,
    /// Who wrote it.
    pub user_id: &'a str,
    /// Its text.
    pub message: &'a str,
    /// The server's post type: empty for what someone wrote.
    pub kind: &'a str,
    /// When it was posted.
    pub create_at: i64,
}

/// Live cached posts in `team_id`'s channels and in direct and group
/// messages (all teams for `None`), newest first. Skip the first `skip`
/// results for which `matches` holds.
pub fn find(
    conn: &Connection,
    team_id: Option<&str>,
    skip: usize,
    limit: usize,
    mut matches: impl FnMut(&Scanned<'_>) -> bool,
) -> Result<Vec<Post>> {
    // Keep JSON and other metadata out of the sort. Only decode the requested page.
    let mut statement = conn.prepare_cached(
        "SELECT rowid, channel_id, user_id, message, kind, create_at FROM posts
         WHERE delete_at = 0 AND +channel_id IN
             (SELECT id FROM channels WHERE ?1 IS NULL OR team_id = ?1 OR team_id = '')
         ORDER BY create_at DESC",
    )?;
    let mut load = conn.prepare_cached(&format!(
        "SELECT {POST_COLUMNS} FROM posts WHERE rowid = ?1"
    ))?;
    let mut found = Vec::new();
    let mut skipped = 0;
    let rows = statement.query_map([team_id], |row| {
        let post = Scanned {
            channel_id: row.get_ref(1)?.as_str()?,
            user_id: row.get_ref(2)?.as_str()?,
            message: row.get_ref(3)?.as_str()?,
            kind: row.get_ref(4)?.as_str()?,
            create_at: row.get(5)?,
        };
        Ok(matches(&post).then_some(row.get::<_, i64>(0)?))
    })?;
    for row in rows {
        let Some(id) = row? else { continue };
        if skipped < skip {
            skipped += 1;
            continue;
        }
        found.push(load.query_row([id], post_from_row)?);
        if found.len() == limit {
            break;
        }
    }
    attach(conn, &mut found)?;
    Ok(found)
}

/// Records a reaction (`reaction_added`); repeating it changes nothing.
/// Ignored when the post is not cached. True when it was new.
pub fn add_reaction(conn: &Connection, reaction: &Reaction) -> Result<bool> {
    let added = conn
        .prepare_cached(
            "INSERT INTO reactions (post_id, user_id, emoji_name, create_at)
         SELECT ?1, ?2, ?3, ?4 WHERE EXISTS (SELECT 1 FROM posts WHERE id = ?1)
         ON CONFLICT (post_id, user_id, emoji_name) DO NOTHING",
        )?
        .execute(params![
            reaction.post_id,
            reaction.user_id,
            reaction.emoji_name,
            reaction.create_at
        ])?;
    Ok(added == 1)
}

/// Adds or removes an acknowledgement in the post's stored metadata
/// (`post_acknowledgement_added/removed`, #220), so who acknowledged shows
/// offline too. `false` when the post is not cached.
pub fn set_acknowledgement(
    conn: &Connection,
    ack: &matty_api::models::PostAcknowledgement,
    acknowledged: bool,
) -> Result<bool> {
    let Some(text) = conn
        .prepare_cached("SELECT metadata FROM posts WHERE id = ?1")?
        .query_row([&ack.post_id], |row| row.get::<_, String>(0))
        .optional()?
    else {
        return Ok(false);
    };
    let mut metadata: PostMetadata = from_json(&text);
    metadata
        .acknowledgements
        .retain(|kept| kept.user_id != ack.user_id);
    if acknowledged {
        metadata.acknowledgements.push(ack.clone());
    }
    conn.prepare_cached("UPDATE posts SET metadata = ?2 WHERE id = ?1")?
        .execute(params![ack.post_id, json(&metadata)])?;
    Ok(true)
}

/// Removes a reaction (`reaction_removed`).
pub fn remove_reaction(conn: &Connection, reaction: &Reaction) -> Result<()> {
    conn.prepare_cached(
        "DELETE FROM reactions WHERE post_id = ?1 AND user_id = ?2 AND emoji_name = ?3",
    )?
    .execute(params![
        reaction.post_id,
        reaction.user_id,
        reaction.emoji_name
    ])?;
    Ok(())
}

/// A post's reactions, oldest first.
pub fn reactions(conn: &Connection, post_id: &str) -> Result<Vec<Reaction>> {
    let mut statement = conn.prepare_cached(
        "SELECT post_id, user_id, emoji_name, create_at FROM reactions
         WHERE post_id = ?1 ORDER BY create_at, user_id, emoji_name",
    )?;
    let reactions = statement
        .query_map([post_id], reaction_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(reactions)
}

const FILE_COLUMNS: &str = "id, post_id, channel_id, name, extension, size, mime_type, width,
    height, has_preview, create_at, delete_at";

fn file_from_row(row: &Row<'_>) -> rusqlite::Result<FileInfo> {
    Ok(FileInfo {
        id: row.get(0)?,
        post_id: row.get(1)?,
        channel_id: row.get(2)?,
        name: row.get(3)?,
        extension: row.get(4)?,
        size: row.get(5)?,
        mime_type: row.get(6)?,
        width: row.get(7)?,
        height: row.get(8)?,
        has_preview_image: row.get(9)?,
        create_at: row.get(10)?,
        delete_at: row.get(11)?,
        ..FileInfo::default()
    })
}

/// The files of a channel's stored posts, newest first, with who posted them.
pub fn channel_files(conn: &Connection, channel_id: &str) -> Result<Vec<FileInfo>> {
    let mut statement = conn.prepare_cached(&format!(
        "SELECT {FILE_COLUMNS}, (SELECT user_id FROM posts WHERE posts.id = files.post_id)
         FROM files
         WHERE delete_at = 0 AND post_id IN
             (SELECT id FROM posts WHERE channel_id = ?1 AND delete_at = 0)
         ORDER BY create_at DESC, id"
    ))?;
    let files = statement
        .query_map([channel_id], |row| {
            Ok(FileInfo {
                user_id: row.get(12)?,
                ..file_from_row(row)?
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(files)
}

/// Inserts or replaces file metadata.
pub fn upsert_files(conn: &Connection, files: &[FileInfo]) -> Result<()> {
    let mut statement = conn.prepare_cached(&format!(
        "INSERT OR REPLACE INTO files ({FILE_COLUMNS})
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
    ))?;
    for file in files {
        statement.execute(params![
            file.id,
            file.post_id,
            file.channel_id,
            file.name,
            file.extension,
            file.size,
            file.mime_type,
            file.width,
            file.height,
            file.has_preview_image,
            file.create_at,
            file.delete_at
        ])?;
    }
    Ok(())
}

/// Saves a draft for a channel (`root_id` empty) or a thread. An empty draft
/// with no files deletes it.
pub fn upsert_draft(conn: &Connection, draft: &Draft) -> Result<()> {
    if draft.message.is_empty() && draft.file_ids.is_empty() {
        return delete_draft(conn, &draft.channel_id, &draft.root_id);
    }
    conn.prepare_cached(
        "INSERT INTO drafts (channel_id, root_id, message, file_ids, props, update_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (channel_id, root_id) DO UPDATE SET
             message = excluded.message, file_ids = excluded.file_ids,
             props = excluded.props, update_at = excluded.update_at
         WHERE excluded.update_at >= drafts.update_at",
    )?
    .execute(params![
        draft.channel_id,
        draft.root_id,
        draft.message,
        json(&draft.file_ids),
        json(&draft.props),
        draft.update_at
    ])?;
    Ok(())
}

/// The draft for a channel or thread.
pub fn draft(conn: &Connection, channel_id: &str, root_id: &str) -> Result<Option<Draft>> {
    Ok(conn
        .prepare_cached(&format!(
            "SELECT {DRAFT_COLUMNS} FROM drafts WHERE channel_id = ?1 AND root_id = ?2"
        ))?
        .query_row([channel_id, root_id], draft_from_row)
        .optional()?)
}

const DRAFT_COLUMNS: &str = "channel_id, root_id, message, file_ids, props, update_at";

fn draft_from_row(row: &Row<'_>) -> rusqlite::Result<Draft> {
    Ok(Draft {
        channel_id: row.get(0)?,
        root_id: row.get(1)?,
        message: row.get(2)?,
        file_ids: from_json(&row.get::<_, String>(3)?),
        props: from_json(&row.get::<_, String>(4)?),
        update_at: row.get(5)?,
        ..Draft::default()
    })
}

/// Every stored draft, newest first: the sidebar marks their channels and
/// the composers restore them after a relaunch.
pub fn drafts(conn: &Connection) -> Result<Vec<Draft>> {
    let drafts = conn
        .prepare_cached(&format!(
            "SELECT {DRAFT_COLUMNS} FROM drafts ORDER BY update_at DESC"
        ))?
        .query_map([], draft_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(drafts)
}

/// Removes a draft (`draft_deleted`, or the message was sent).
pub fn delete_draft(conn: &Connection, channel_id: &str, root_id: &str) -> Result<()> {
    conn.prepare_cached("DELETE FROM drafts WHERE channel_id = ?1 AND root_id = ?2")?
        .execute([channel_id, root_id])?;
    Ok(())
}

/// Inserts or replaces followed threads from `users/{id}/teams/{team}/threads`
/// (or `thread_updated`), and stores each root post.
pub fn upsert_threads(conn: &Connection, team_id: &str, threads: &[UserThread]) -> Result<()> {
    let mut statement = conn.prepare_cached(
        "INSERT INTO threads (id, team_id, channel_id, reply_count, last_reply_at,
             last_viewed_at, unread_replies, unread_mentions, is_following, participants, delete_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9, ?10)
         ON CONFLICT (id) DO UPDATE SET
             team_id = excluded.team_id, channel_id = excluded.channel_id,
             reply_count = excluded.reply_count, last_reply_at = excluded.last_reply_at,
             last_viewed_at = excluded.last_viewed_at,
             unread_replies = excluded.unread_replies,
             unread_mentions = excluded.unread_mentions, is_following = 1,
             participants = excluded.participants, delete_at = excluded.delete_at",
    )?;
    // The threads API sends its roots without metadata: a cached root
    // keeps its files, reactions and previews.
    let bare: Vec<&str> = threads
        .iter()
        .map(|thread| &thread.post)
        .filter(|root| !root.id.is_empty() && root.metadata == PostMetadata::default())
        .map(|root| root.id.as_str())
        .collect();
    let cached: HashMap<String, PostMetadata> = posts_by_ids(conn, &bare)?
        .into_iter()
        .map(|post| (post.id, post.metadata))
        .collect();
    for thread in threads {
        statement.execute(params![
            thread.id,
            team_id,
            thread.post.channel_id,
            thread.reply_count,
            thread.last_reply_at,
            thread.last_viewed_at,
            thread.unread_replies,
            thread.unread_mentions,
            id_list(thread.participants.iter().map(|user| user.id.as_str())),
            thread.delete_at
        ])?;
    }
    let roots: Vec<Post> = threads
        .iter()
        .filter(|thread| !thread.post.id.is_empty())
        .map(|thread| {
            let mut root = thread.post.clone();
            if root.metadata == PostMetadata::default()
                && let Some(metadata) = cached.get(&root.id)
            {
                root.metadata = metadata.clone();
            }
            // Its root comes with no reply count (`thread_updated` after the
            // user's own reply, or a Threads page); the thread's own count
            // keeps the channel's "N replies" footer.
            root.reply_count = root.reply_count.max(thread.reply_count);
            root
        })
        .collect();
    insert_posts(conn, &roots)
}

/// Records that the user read a thread up to `viewed_at` (`thread_read_changed`).
pub fn mark_thread_read(
    conn: &Connection,
    thread_id: &str,
    viewed_at: i64,
    unread_replies: i64,
    unread_mentions: i64,
) -> Result<()> {
    conn.prepare_cached(
        "UPDATE threads SET last_viewed_at = ?2, unread_replies = ?3, unread_mentions = ?4
         WHERE id = ?1",
    )?
    .execute(params![
        thread_id,
        viewed_at,
        unread_replies,
        unread_mentions
    ])?;
    Ok(())
}

/// When the newest reply in a followed thread was posted, if the thread is
/// stored.
pub fn thread_last_reply_at(conn: &Connection, thread_id: &str) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached("SELECT last_reply_at FROM threads WHERE id = ?1")?
        .query_row([thread_id], |row| row.get(0))
        .optional()?)
}

/// Records that the user read every followed thread in a team, direct and
/// group messages' included, up to `viewed_at` ("Mark all as read" in the
/// Threads view).
pub fn mark_team_threads_read(conn: &Connection, team_id: &str, viewed_at: i64) -> Result<()> {
    conn.prepare_cached(
        "UPDATE threads SET last_viewed_at = MAX(last_viewed_at, ?2), unread_replies = 0,
             unread_mentions = 0
         WHERE (team_id = ?1 OR channel_id IN (SELECT id FROM channels WHERE team_id = ''))
           AND is_following = 1",
    )?
    .execute(params![team_id, viewed_at])?;
    Ok(())
}

/// Records that the user read every followed thread in a channel up to
/// `viewed_at`, as another client marking a conversation read does.
pub fn mark_channel_threads_read(
    conn: &Connection,
    channel_id: &str,
    viewed_at: i64,
) -> Result<()> {
    conn.prepare_cached(
        "UPDATE threads SET last_viewed_at = MAX(last_viewed_at, ?2), unread_replies = 0,
             unread_mentions = 0
         WHERE channel_id = ?1 AND is_following = 1",
    )?
    .execute(params![channel_id, viewed_at])?;
    Ok(())
}

/// Stops listing a thread the user unfollowed (`thread_follow_changed`).
pub fn set_following(conn: &Connection, thread_id: &str, following: bool) -> Result<()> {
    conn.prepare_cached("UPDATE threads SET is_following = ?2 WHERE id = ?1")?
        .execute(params![thread_id, following])?;
    // Nobody has replied to it yet, so it has no thread.
    conn.prepare_cached("UPDATE posts SET is_following = ?2 WHERE id = ?1")?
        .execute(params![thread_id, following])?;
    Ok(())
}

/// Up to `limit` followed threads in a team, latest reply first, optionally
/// only those with unread replies. Threads in direct and group messages
/// belong to every team, as the server lists them. Only threads in
/// channels the user is in count: one the user left (perhaps while an
/// older Matty kept its threads) or that was archived is left out, as the
/// server's list leaves it.
pub fn threads(
    conn: &Connection,
    team_id: &str,
    unread_only: bool,
    limit: usize,
) -> Result<Vec<ThreadSummary>> {
    let unread = if unread_only {
        "AND th.unread_replies > 0"
    } else {
        ""
    };
    let mut statement = conn.prepare_cached(&format!(
        "SELECT th.id, th.channel_id, th.reply_count, th.last_reply_at, th.last_viewed_at,
                th.unread_replies, th.unread_mentions, th.participants
         FROM threads th
         JOIN channels ch ON ch.id = th.channel_id
         WHERE (th.team_id = ?1 OR ch.team_id = '')
           AND th.is_following = 1 AND th.delete_at = 0 AND ch.delete_at = 0 {unread}
           AND EXISTS (SELECT 1 FROM channel_members m WHERE m.channel_id = ch.id)
         ORDER BY th.last_reply_at DESC, th.id LIMIT ?2"
    ))?;
    let threads = statement
        .query_map(params![team_id, sql_limit(limit)], |row| {
            let participants: String = row.get(7)?;
            Ok(ThreadSummary {
                id: row.get(0)?,
                channel_id: row.get(1)?,
                reply_count: row.get(2)?,
                last_reply_at: row.get(3)?,
                last_viewed_at: row.get(4)?,
                unread_replies: row.get(5)?,
                unread_mentions: row.get(6)?,
                participants: from_json(&participants),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(threads)
}

/// The text of up to `limit` cached posts in a channel newer than `after`
/// that someone other than `user_id` wrote, newest first; with
/// `roots_only`, thread replies are left out.
pub fn unread_messages(
    conn: &Connection,
    channel_id: &str,
    user_id: &str,
    after: i64,
    roots_only: bool,
    limit: usize,
) -> Result<Vec<String>> {
    let limit = sql_limit(limit);
    let messages = conn
        .prepare_cached(
            "SELECT message FROM posts
             WHERE channel_id = ?1 AND user_id != ?2 AND create_at > ?3 AND delete_at = 0
               AND (?4 = 0 OR root_id = '')
             ORDER BY create_at DESC LIMIT ?5",
        )?
        .query_map(
            params![channel_id, user_id, after, roots_only, limit],
            |row| row.get(0),
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(messages)
}

/// The key under which a channel's `since` cursor is stored.
pub fn channel_since_key(channel_id: &str) -> String {
    format!("posts_since:{channel_id}")
}

/// Every channel with a `since` cursor, and where that is.
pub fn channel_cursors(conn: &Connection) -> Result<Vec<(String, i64)>> {
    let mut statement = conn.prepare_cached(
        "SELECT substr(key, length('posts_since:') + 1), CAST(value AS INTEGER)
         FROM sync_cursors WHERE key >= 'posts_since:' AND key < 'posts_since;'",
    )?;
    let cursors = statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(cursors)
}

/// A sync cursor's value.
pub fn cursor(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT value FROM sync_cursors WHERE key = ?1")?
        .query_row([key], |row| row.get(0))
        .optional()?)
}

/// Sets a sync cursor.
pub fn set_cursor(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO sync_cursors (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )?
    .execute([key, value])?;
    Ok(())
}

/// Moves a `since` cursor forward, never back: server timestamps only grow,
/// and an out-of-order write must not make the next catch-up miss posts.
pub fn advance_since(conn: &Connection, key: &str, at: i64) -> Result<i64> {
    conn.prepare_cached(
        "INSERT INTO sync_cursors (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = MAX(CAST(value AS INTEGER), CAST(excluded.value AS INTEGER))",
    )?
    .execute(params![key, at.to_string()])?;
    let value = cursor(conn, key)?.unwrap_or_default();
    Ok(value.parse().unwrap_or(at))
}

/// Changes a root post's reply count by `delta` when a reply arrives or is
/// deleted. Returns whether the root is cached.
pub fn add_replies(conn: &Connection, root_id: &str, delta: i64) -> Result<bool> {
    let changed = conn
        .prepare_cached("UPDATE posts SET reply_count = MAX(reply_count + ?2, 0) WHERE id = ?1")?
        .execute(params![root_id, delta])?;
    Ok(changed > 0)
}

/// A reply by `user_id` at `at` arrived under `root_id`: the root's reply
/// footer moves its last reply time and puts the author last among who
/// replied, as the server orders them. Ignored when the root is not cached.
pub fn note_reply(conn: &Connection, root_id: &str, user_id: &str, at: i64) -> Result<()> {
    let Some(stored) = conn
        .prepare_cached("SELECT participants FROM posts WHERE id = ?1")?
        .query_row([root_id], |row| row.get::<_, String>(0))
        .optional()?
    else {
        return Ok(());
    };
    let mut participants: Vec<String> = from_json(&stored);
    participants.retain(|id| id != user_id);
    participants.push(user_id.to_owned());
    conn.prepare_cached(
        "UPDATE posts SET last_reply_at = MAX(last_reply_at, ?2), participants = ?3
         WHERE id = ?1",
    )?
    .execute(params![root_id, at, json(&participants)])?;
    Ok(())
}

/// Whether any of `posts` is the root of a stored thread, so a Threads
/// list that shows it needs its fresh copy.
pub fn has_thread_root(conn: &Connection, posts: &[Post]) -> Result<bool> {
    if posts.is_empty() {
        return Ok(false);
    }
    let ids = id_list(posts.iter().map(|post| post.id.as_str()));
    Ok(conn
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM threads WHERE id IN (SELECT value FROM json_each(?1)))",
        )?
        .query_row([&ids], |row| row.get(0))?)
}

/// The team a followed thread is listed under, if cached: empty for one in
/// a direct or group message, which every team lists.
pub fn thread_team(conn: &Connection, thread_id: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached(
            "SELECT COALESCE(ch.team_id, th.team_id) FROM threads th
             LEFT JOIN channels ch ON ch.id = th.channel_id WHERE th.id = ?1",
        )?
        .query_row([thread_id], |row| row.get(0))
        .optional()?)
}

/// Drops a channel's cached posts, with their reactions and files, before a
/// fresh page replaces them. Posts still waiting in the outbox stay, and so
/// do the first messages of followed threads: the Threads list leaves out a
/// thread without one.
pub fn clear_channel(conn: &Connection, channel_id: &str) -> Result<usize> {
    let removed = conn
        .prepare_cached(
            "DELETE FROM posts WHERE channel_id = ?1
               AND id NOT IN (SELECT id FROM threads WHERE is_following = 1)
               AND id NOT IN (SELECT pending_post_id FROM outbox)",
        )?
        .execute([channel_id])?;
    conn.prepare_cached(
        "DELETE FROM files WHERE channel_id = ?1 AND post_id != ''
           AND post_id NOT IN (SELECT id FROM posts WHERE channel_id = ?1)",
    )?
    .execute([channel_id])?;
    Ok(removed)
}

/// The key for a team's thread-list `since` cursor.
pub fn threads_since_key(team_id: &str) -> String {
    format!("threads_since:{team_id}")
}

/// Moves a channel's `since` cursor to the newest server time on `post`,
/// for one that came as news: from a live event or a catch-up's answer,
/// which nothing older is still missing behind. A page of posts says
/// nothing of what else was edited or deleted, so storing one leaves the
/// cursor alone.
pub fn note_seen(conn: &Connection, post: &Post) -> Result<()> {
    let at = post
        .update_at
        .max(post.create_at)
        .max(post.edit_at)
        .max(post.delete_at);
    if at > 0 && !post.channel_id.is_empty() {
        advance_since(conn, &channel_since_key(&post.channel_id), at)?;
    }
    Ok(())
}

/// Removes a post outright, as when the user discards an unsent message.
/// Unlike [`mark_deleted`], nothing is kept.
pub fn remove_post(conn: &Connection, post_id: &str) -> Result<bool> {
    let removed = conn
        .prepare_cached("DELETE FROM posts WHERE id = ?1")?
        .execute([post_id])?;
    conn.prepare_cached("DELETE FROM files WHERE post_id = ?1")?
        .execute([post_id])?;
    Ok(removed > 0)
}

/// The newest `create_at` among a channel's cached posts, or 0.
pub fn newest_create_at(conn: &Connection, channel_id: &str) -> Result<i64> {
    Ok(conn
        .prepare_cached("SELECT COALESCE(MAX(create_at), 0) FROM posts WHERE channel_id = ?1")?
        .query_row([channel_id], |row| row.get(0))?)
}
