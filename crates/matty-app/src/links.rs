//! Where a link in a message goes (#85, #103): `~channel`, `@user` and
//! `#hashtag` (rewritten to `matty://` links by `matty-markdown`), this
//! server's permalinks and channel URLs, and everything else in the
//! browser. [`route`] decides; the window acts on the answer.

use gpui_kit::{
    App, ElementId, IntoElement, ParentElement as _, SharedString, Styled as _, Window, div,
};
use std::sync::Arc;

use crate::t;
use crate::ui::{
    alert_dialog::{alert_dialog, alert_dialog_action, alert_dialog_cancel},
    button::ButtonVariant,
    collapsible::ShowMore,
    dialog::{DialogHandle, dialog_description, dialog_popup, dialog_title},
    markdown::{
        CustomEmoji as CustomEmojiImages, EntityLinks, MarkdownBlocks, MarkdownImages,
        MarkdownView, markdown_with,
    },
    theme::UiTheme,
};

/// Where a clicked link goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkTarget {
    /// A channel by URL name: in `team` (a team name) from a channel URL,
    /// or in the team on screen from `~name`.
    Channel { team: Option<String>, name: String },
    /// A person by username.
    User(String),
    /// A hashtag, without the `#`: a message search for it.
    Hashtag(String),
    /// A post on this server: its channel, at the post.
    Permalink { team: String, post_id: String },
    /// Add these people to the channel: the server's "did not get
    /// notified" message offers it (#1018).
    AddToChannel {
        channel_id: String,
        user_ids: Vec<String>,
    },
    /// Nothing to open: `@here`, an emoji, or a `matty://` link Matty
    /// does not know.
    Nothing,
    /// Anywhere else: the system browser.
    External(String),
}

/// Where `url` goes. `server` is the signed-in server's address, and
/// `teams` the names of the user's teams: a channel URL in another team
/// opens in the browser, since Matty cannot show it.
pub fn route(url: &str, server: Option<&str>, teams: &[&str]) -> LinkTarget {
    if let Some(entity) = url.strip_prefix("matty://") {
        return entity_target(entity);
    }
    server
        .and_then(|server| server_target(url, server, Some(teams)))
        .unwrap_or_else(|| LinkTarget::External(url.to_owned()))
}

/// `matty://user/ana` and the rest of `matty-markdown`'s entity links.
fn entity_target(entity: &str) -> LinkTarget {
    let (kind, value) = entity.split_once('/').unwrap_or((entity, ""));
    if value.is_empty() {
        return LinkTarget::Nothing;
    }
    match kind {
        "user" => LinkTarget::User(value.to_owned()),
        "channel" => LinkTarget::Channel {
            team: None,
            name: value.to_owned(),
        },
        "hashtag" => LinkTarget::Hashtag(value.to_owned()),
        "add-to-channel" => match value.split_once('/') {
            Some((channel_id, ids)) if !channel_id.is_empty() && !ids.is_empty() => {
                LinkTarget::AddToChannel {
                    channel_id: channel_id.to_owned(),
                    user_ids: ids.split(',').map(str::to_owned).collect(),
                }
            }
            _ => LinkTarget::Nothing,
        },
        _ => LinkTarget::Nothing,
    }
}

/// Whether `url` is a post, channel or direct message page of `server`,
/// whichever team it names: a link Matty can open once it shows that
/// server (#206), whose teams it does not know until then.
pub fn opens_on(url: &str, server: &str) -> bool {
    server_target(url, server, None).is_some()
}

/// A link into this server's web app: `{server}/{team}/pl/{post_id}`,
/// `{server}/{team}/channels/{name}` or `{server}/{team}/messages/@{user}`.
/// With `teams`, a channel or direct message link opens only through one
/// of them; with `None`, through any.
fn server_target(url: &str, server: &str, teams: Option<&[&str]>) -> Option<LinkTarget> {
    let url = url::Url::parse(url).ok()?;
    let server = url::Url::parse(server).ok()?;
    if url.origin() != server.origin() {
        return None;
    }
    let base: Vec<&str> = server.path_segments()?.filter(|s| !s.is_empty()).collect();
    let segments: Vec<&str> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    let rest = segments.strip_prefix(base.as_slice())?;
    let [team, kind, value] = rest else {
        return None;
    };
    let id_char = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    let id_like = |value: &str| !value.is_empty() && value.chars().all(id_char);
    let known =
        teams.is_none_or(|teams| teams.iter().any(|known| known.eq_ignore_ascii_case(team)));
    match *kind {
        // A post id names one post on the server, whichever team the link
        // went through.
        "pl" if id_like(value) => Some(LinkTarget::Permalink {
            team: (*team).to_owned(),
            post_id: (*value).to_owned(),
        }),
        "channels" if known && id_like(value) => Some(LinkTarget::Channel {
            team: Some((*team).to_owned()),
            name: (*value).to_owned(),
        }),
        "messages" if known => {
            let user = value.strip_prefix('@')?;
            // Usernames, unlike channel names and post IDs, can contain dots.
            (!user.is_empty() && user.chars().all(|c| id_char(c) || c == '.'))
                .then(|| LinkTarget::User(user.to_owned()))
        }
        _ => None,
    }
}

/// The mentions in a body that are the viewer's: `@username`, and
/// `@here`, `@channel` and `@all` when those notify them. Mattermost fills
/// these and shows every other mention as a link.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OwnMentions {
    /// The viewer's username, without the `@`; empty matches nothing.
    pub username: SharedString,
    /// Whether `@here`, `@channel` and `@all` count.
    pub channel_wide: bool,
    /// The user groups the viewer is in, by `@name` (#1057).
    pub groups: Arc<[String]>,
    /// Words the body highlights, as Mattermost does: the viewer's first
    /// name when it mentions them, their keywords and highlight-only
    /// keywords, and among search results the search's terms. See
    /// [`matty_markdown::mark_words_in_source`] for how they match.
    pub marks: Arc<[String]>,
}

impl OwnMentions {
    pub fn of(keys: &matty_notify::MentionKeys) -> Self {
        Self {
            username: keys.username.clone().into(),
            channel_wide: keys.channel_wide,
            groups: keys.groups.iter().cloned().collect(),
            marks: keys
                .first_name
                .iter()
                .chain(&keys.keywords)
                .chain(&keys.highlight)
                // `@name` keywords are mentions, which show as chips.
                .filter(|word| !word.starts_with('@') && !word.trim().is_empty())
                .cloned()
                .collect(),
        }
    }

    /// These mentions, also highlighting `words`.
    pub fn with_marks(mut self, words: impl IntoIterator<Item = String>) -> Self {
        let mut marks = self.marks.to_vec();
        marks.extend(words);
        self.marks = marks.into();
        self
    }

    /// Whether the entity link `target` (the part after `matty:`, such as
    /// `//user/arya`) is one of the viewer's mentions.
    pub fn matches(&self, target: &str) -> bool {
        match target.strip_prefix("//") {
            Some(rest) => match rest.split_once('/') {
                Some(("user", name)) => {
                    (!self.username.is_empty() && name.eq_ignore_ascii_case(&self.username))
                        || self
                            .groups
                            .iter()
                            .any(|group| name.eq_ignore_ascii_case(group))
                }
                Some(("special", _)) => self.channel_wide,
                _ => false,
            },
            None => false,
        }
    }
}

/// A message body: Markdown with `~channel`, `@user` and `#hashtag` as
/// gpuicn entity chips, and every click, chip or link, handed to
/// `on_link` with its URL. A body taller than about 600 px collapses
/// behind Show more, as in Mattermost (#682).
///
/// `body` is a post's stored text: its Markdown source is worked out once
/// per body and custom emoji list (see [`cached_source`]), not every frame.
#[allow(clippy::too_many_arguments)]
pub fn message_body(
    id: impl Into<ElementId>,
    body: &SharedString,
    image_sizes: &[(SharedString, u32, u32)],
    on_link: impl Fn(&SharedString, &mut Window, &mut App) + Clone + Send + Sync + 'static,
    on_link_menu: Option<LinkMenu>,
    own: &OwnMentions,
    edited: Option<EditedMark>,
    channels: &ChannelMentions,
    image_width: f32,
    cx: &App,
) -> ShowMore {
    let id = id.into();
    let (source, emoji_only) = cached_source(body, channels, cx);
    let source = if own.marks.is_empty() {
        source
    } else {
        marked_source(source, &own.marks)
    };
    let source = match &edited {
        Some(edited) => edited_source(source, edited.undo.is_some()),
        None => source,
    };
    let sized = sized_images(body, image_sizes);
    let mut view = markdown_from_source(
        id.clone(),
        source,
        sized.as_deref().unwrap_or(image_sizes),
        on_link,
        on_link_menu,
        own,
        image_width,
        cx,
    );
    if let Some(edited) = edited {
        view = view.plugin(edited);
    }
    // As in Mattermost, a message of nothing but emoji shows them large.
    if emoji_only {
        view = view.text_size(UiTheme::read(cx).text(30.));
    }
    // As in Mattermost: a button on a rule, the whole row easy to hit.
    ShowMore::new((id, "more"), view).divider_button()
}

/// `image_sizes` with the sizes `body` gives its images with Mattermost's
/// `![alt](url =WIDTHxHEIGHT)`, or `None` when it gives none. A width or
/// height alone keeps the image's shape, when the server measured it.
fn sized_images(
    body: &str,
    image_sizes: &[(SharedString, u32, u32)],
) -> Option<Vec<(SharedString, u32, u32)>> {
    if !body.contains(" =") {
        return None;
    }
    let (_, given) = matty_markdown::image_dimensions(body);
    if given.is_empty() {
        return None;
    }
    let measured = |url: &str| {
        image_sizes
            .iter()
            .find(|(known, ..)| known.as_ref() == url)
            .map(|(_, width, height)| (*width, *height))
            .filter(|(width, height)| *width > 0 && *height > 0)
    };
    let scaled = |value: u32, to: u32, from: u32| {
        u32::try_from(u64::from(value) * u64::from(to) / u64::from(from)).unwrap_or(u32::MAX)
    };
    let mut sizes = image_sizes.to_vec();
    for image in given {
        let size = match (image.width, image.height) {
            (Some(width), Some(height)) => Some((width, height)),
            (Some(width), None) => measured(&image.url).map(|(known_width, known_height)| {
                (width, scaled(width, known_height, known_width))
            }),
            (None, Some(height)) => measured(&image.url).map(|(known_width, known_height)| {
                (scaled(height, known_width, known_height), height)
            }),
            (None, None) => None,
        };
        if let Some((width, height)) = size {
            sizes.push((image.url.into(), width.max(1), height.max(1)));
        }
    }
    Some(sizes)
}

/// Whether `body` is only emoji: glyphs or `:name:` codes `known` knows,
/// with nothing but spaces between them.
fn only_emoji(body: &str, known: &dyn Fn(&str) -> bool) -> bool {
    let body = body.trim();
    if body.is_empty() || body.len() > 400 {
        return false;
    }
    body.split_whitespace().all(|word| {
        let mut rest = word;
        while !rest.is_empty() {
            if let Some(after) = rest.strip_prefix(':')
                && let Some(end) = after.find(':')
                && end > 0
                && known(&after[..end])
            {
                rest = &after[end + 1..];
                continue;
            }
            let glyphs = rest.find(':').unwrap_or(rest.len());
            if glyphs == 0 || !emoji_glyphs(&rest[..glyphs]) {
                return false;
            }
            rest = &rest[glyphs..];
        }
        true
    })
}

/// Whether `text` is made of emoji characters and their joiners alone. A
/// digit, `#` or `*` counts only as part of a keycap.
fn emoji_glyphs(text: &str) -> bool {
    let keycap = text.contains('\u{20E3}');
    text.chars().all(|c| match u32::from(c) {
        0x30..=0x39 | 0x23 | 0x2A => keycap,
        0x200D | 0xFE0F | 0x20E3 | 0xE0020..=0xE007F => true,
        0xA9 | 0xAE | 0x203C | 0x2049 | 0x2122 | 0x2139 | 0x2194..=0x21AA => true,
        0x231A..=0x23FF | 0x24C2 | 0x25AA..=0x25FE | 0x2600..=0x27BF => true,
        0x2934 | 0x2935 | 0x2B05..=0x2B55 | 0x3030 | 0x303D | 0x3297 | 0x3299 => true,
        0x1F000..=0x1FAFF => true,
        _ => false,
    })
}

/// How many bodies' sources [`cached_source`] keeps before starting over:
/// a few screens of every open view.
const SOURCE_CACHE_LIMIT: usize = 4096;

/// Message bodies' Markdown sources, by body text.
#[derive(Default)]
struct SourceCache {
    /// The custom emoji list the sources were made with: its identity and
    /// generation.
    emoji: (usize, u64),
    /// The channel names the sources were made with, likewise.
    channels: (usize, u64),
    /// Whether the sources were made with Markdown on.
    formatting: bool,
    /// Whether the sources were made with emoticons as emoji.
    emoticons: bool,
    /// The issue-key rules the sources were made with (#1507).
    rules: Vec<crate::settings::LinkRule>,
    // The source and whether to lay it out at the large emoji size, by
    // body and the channels the server found mentioned in it.
    sources: std::collections::HashMap<(SharedString, ChannelMentions), (SharedString, bool)>,
}

thread_local! {
    static EDITED: std::cell::RefCell<std::collections::HashMap<SharedString, SharedString>> =
        std::cell::RefCell::default();
    static SOURCES: std::cell::RefCell<SourceCache> = std::cell::RefCell::default();
    static MARKED: std::cell::RefCell<std::collections::HashMap<(SharedString, u64), SharedString>> =
        std::cell::RefCell::default();
}

/// Where [`EditedMark`] finds itself in a message's source.
const EDITED_SCHEME: &str = "matty-edited";

/// Mattermost's "✎ Edited" after a message's words: inline at the end of
/// its last paragraph, or on a line of its own after a list, code or a
/// table. On the user's own message a click opens the edit history, and
/// right after the user's edit an Undo follows it (`edit_undo`).
pub struct EditedMark {
    on_click: Option<OpenHistory>,
    since_read: bool,
    /// The post whose edit Undo takes back, while it is offered.
    undo: Option<SharedString>,
}

/// What a click on [`EditedMark`] does.
pub type OpenHistory = Arc<dyn Fn(&mut Window, &mut App) + Send + Sync>;

impl EditedMark {
    /// The marker; `on_click`, for the user's own message, opens its edit
    /// history.
    pub fn new(on_click: Option<OpenHistory>) -> Self {
        Self {
            on_click,
            since_read: false,
            undo: None,
        }
    }

    /// Says the message changed after the user last read the channel
    /// (#2038), in the link color.
    pub fn since_read(mut self, since_read: bool) -> Self {
        self.since_read = since_read;
        self
    }

    /// Follows the marker with Undo for the edit of `post`.
    pub fn undo(mut self, post: Option<SharedString>) -> Self {
        self.undo = post;
        self
    }

    fn element(&self, cx: &App) -> gpui_kit::AnyElement {
        use gpui_kit::Styled as _;
        let theme = UiTheme::read(cx).clone();
        let open = self.on_click.clone().map(|on_click| {
            std::rc::Rc::new(move |window: &mut Window, cx: &mut App| on_click(window, cx))
                as crate::channel::OpenEditHistory
        });
        // More than a word's gap from the words, as in Mattermost.
        div()
            .flex()
            .pl(theme.space(2.))
            .child(crate::channel::edited_hint(
                "edited.mark",
                open,
                self.since_read,
                self.undo.clone(),
                &theme,
            ))
            .into_any_element()
    }
}

impl gpui_kit::component::text::MarkdownPlugin for EditedMark {
    fn name(&self) -> &str {
        EDITED_SCHEME
    }

    fn parse(
        &self,
        node: &gpui_kit::component::text::markdown_ast::Node,
        _cx: &gpui_kit::component::text::MarkdownParseContext<'_>,
    ) -> Option<gpui_kit::component::text::MarkdownNode> {
        let gpui_kit::component::text::markdown_ast::Node::Link(link) = node else {
            return None;
        };
        link.url.strip_prefix(EDITED_SCHEME)?.strip_prefix(':')?;
        // Copying the message leaves the marker out.
        Some(
            gpui_kit::component::text::MarkdownNode::new(EDITED_SCHEME, ())
                .text(String::new())
                .accessibility_label(crate::t!("chan-edited").to_string()),
        )
    }

    fn render(
        &self,
        _node: &gpui_kit::component::text::MarkdownNode,
        _window: &mut Window,
        cx: &mut App,
    ) -> impl IntoElement {
        self.element(cx)
    }

    fn render_inline(
        &self,
        _node: &gpui_kit::component::text::MarkdownNode,
        _context: &gpui_kit::component::text::InlineRenderContext,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<gpui_kit::component::text::InlineElement> {
        // Its baseline on the line's, though its text is smaller: by
        // default the box would sit on the line's descent, below it.
        let theme = UiTheme::read(cx).clone();
        let font = gpui_kit::font(theme.fonts.body.clone());
        let text = window.text_system();
        let (id, size) = (
            text.resolve_font(&font),
            theme.text(crate::style::META.size),
        );
        // As GPUI places a line's glyphs in its box; font metrics give the
        // descent below the baseline as a negative number.
        let (ascent, descent) = (text.ascent(id, size), text.descent(id, size).abs());
        let baseline = (theme.text(crate::style::META.line) - ascent - descent) / 2. + ascent;
        Some(
            gpui_kit::component::text::InlineElement::new(self.element(cx)).with_baseline(baseline),
        )
    }
}

/// `source` with the [`EditedMark`] link at its end: inside its last
/// paragraph, or after its last block when that is no paragraph. Made once
/// per source. While Undo follows the marker the link says so, so the text
/// is laid out again with it and again without it.
fn edited_source(source: SharedString, undo: bool) -> SharedString {
    let with_link = |source: &SharedString| -> SharedString {
        let in_paragraph = matches!(
            matty_markdown::parse(source).blocks.last(),
            Some(matty_markdown::Block::Paragraph(_))
        );
        let gap = if in_paragraph { " " } else { "\n\n" };
        let target = if undo { "undo" } else { "" };
        format!(
            "{}{gap}[edited]({EDITED_SCHEME}:{target})",
            source.trim_end()
        )
        .into()
    };
    // Undo shows on one message for a few seconds; it needs no cache.
    if undo {
        return with_link(&source);
    }
    EDITED.with_borrow_mut(|cache| {
        if let Some(edited) = cache.get(&source) {
            return edited.clone();
        }
        if cache.len() >= SOURCE_CACHE_LIMIT {
            cache.clear();
        }
        let edited = with_link(&source);
        cache.insert(source, edited.clone());
        edited
    })
}

/// A body's Markdown `source` with `marks` highlighted, worked out once per
/// source and list of words.
fn marked_source(source: SharedString, marks: &Arc<[String]>) -> SharedString {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    marks.hash(&mut hasher);
    let key = (source.clone(), hasher.finish());
    MARKED.with_borrow_mut(|cache| {
        if let Some(marked) = cache.get(&key) {
            return marked.clone();
        }
        if cache.len() >= SOURCE_CACHE_LIMIT {
            cache.clear();
        }
        let marked: SharedString = matty_markdown::mark_words_in_source(&source, marks).into();
        cache.insert(key, marked.clone());
        marked
    })
}

/// [`body_source`] for a stored body, made once per body text and custom
/// emoji list (#788): a hash lookup a frame instead of the fence, emoji
/// and line-break passes. The same `SharedString` comes back each frame,
/// so the text view recognizes a long one by pointer.
fn cached_source(
    body: &SharedString,
    mentioned: &ChannelMentions,
    cx: &App,
) -> (SharedString, bool) {
    let custom = cx.try_global::<crate::emoji::CustomEmoji>();
    let emoji = custom.map_or((0, 0), crate::emoji::CustomEmoji::identity);
    let channel_names = cx.try_global::<ChannelNames>();
    let channels = channel_names.map_or((0, 0), ChannelNames::identity);
    let (formatting, emoticons) =
        crate::settings::SettingsStore::try_global(cx).map_or((true, true), |store| {
            let settings = store.read(cx).get();
            (settings.formatting, settings.emoticons)
        });
    let store = crate::settings::SettingsStore::try_global(cx);
    let rules = store
        .as_ref()
        .map_or(&[][..], |store| store.read(cx).get().link_rules.as_slice());
    SOURCES.with_borrow_mut(|cache| {
        if cache.emoji != emoji
            || cache.channels != channels
            || cache.formatting != formatting
            || cache.emoticons != emoticons
            || cache.rules != rules
            || cache.sources.len() >= SOURCE_CACHE_LIMIT
        {
            cache.emoji = emoji;
            cache.channels = channels;
            cache.formatting = formatting;
            cache.emoticons = emoticons;
            cache.rules = rules.to_vec();
            cache.sources.clear();
        }
        let key = (body.clone(), mentioned.clone());
        if let Some(source) = cache.sources.get(&key) {
            return source.clone();
        }
        let is_custom = |name: &str| custom.is_some_and(|known| known.contains(name));
        let source: SharedString = if formatting {
            let source = body_source_with(body, emoticons, &is_custom, rules);
            resolve_channels(&source, channel_names, mentioned)
        } else {
            plain_source(body)
        }
        .into();
        let converted;
        let text = if emoticons {
            converted = matty_markdown::emoticons_as_emoji_codes(body);
            converted.as_str()
        } else {
            body.as_ref()
        };
        let emoji_only = only_emoji(text, &|name| {
            crate::emoji::lookup(name).is_some() || is_custom(name)
        });
        cache.sources.insert(key, (source.clone(), emoji_only));
        (source, emoji_only)
    })
}

/// The display names of the channels the user is in, by URL name, so a
/// `~town-square` mention reads `~Town Square` as in Mattermost.
#[derive(Clone, Default)]
pub struct ChannelNames(
    std::rc::Rc<std::cell::RefCell<std::collections::HashMap<String, String>>>,
    /// Bumped by each change, for the caches made from the names.
    std::rc::Rc<std::cell::Cell<u64>>,
);

impl gpui_kit::Global for ChannelNames {}

impl ChannelNames {
    /// Replaces the names, keeping the caches when nothing changed.
    pub fn set(&self, names: std::collections::HashMap<String, String>) {
        if *self.0.borrow() != names {
            *self.0.borrow_mut() = names;
            self.1.set(self.1.get() + 1);
        }
    }

    /// Which list this is and how often it changed.
    pub fn identity(&self) -> (usize, u64) {
        (std::rc::Rc::as_ptr(&self.0) as usize, self.1.get())
    }
}

/// The channels the server found mentioned in a post, by URL name, with
/// their display names (`props.channel_mentions`): a public channel the
/// user is not in, or one archived or renamed since, still links where the
/// post mentions it, as in Mattermost.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct ChannelMentions(Arc<[(String, String)]>);

impl ChannelMentions {
    pub fn of(post: &matty_api::models::Post) -> Self {
        let Some(serde_json::Value::Object(mentions)) = post.props.get("channel_mentions") else {
            return Self::default();
        };
        let mut known: Vec<(String, String)> = mentions
            .iter()
            .map(|(name, value)| {
                let shown = match value {
                    serde_json::Value::String(shown) => Some(shown.as_str()),
                    value => value.get("display_name").and_then(|shown| shown.as_str()),
                };
                (name.to_ascii_lowercase(), shown.unwrap_or(name).to_owned())
            })
            .collect();
        known.sort();
        Self(known.into())
    }

    #[cfg(test)]
    pub fn named(known: &[(&str, &str)]) -> Self {
        Self(
            known
                .iter()
                .map(|(name, shown)| ((*name).to_owned(), (*shown).to_owned()))
                .collect(),
        )
    }

    fn get(&self, name: &str) -> Option<String> {
        self.0
            .iter()
            .find(|(known, _)| known == name)
            .map(|(_, shown)| shown.clone())
    }
}

/// `source` with its `~name` links resolved as Mattermost resolves them:
/// a channel the user is in, or one the post was found to mention,
/// links under its display name; any other `~word` stays text.
pub(crate) fn resolve_channels(
    source: &str,
    names: Option<&ChannelNames>,
    mentioned: &ChannelMentions,
) -> String {
    if !source.contains("](matty://channel/") {
        return source.to_owned();
    }
    let names = names.map(|names| names.0.borrow());
    matty_markdown::resolve_channel_links(source, &|name| {
        names
            .as_ref()
            .and_then(|names| names.get(name).cloned())
            .or_else(|| mentioned.get(name))
    })
}

/// Opens a menu for a link right-clicked in a message, at the pointer.
pub type LinkMenu = std::sync::Arc<
    dyn Fn(&SharedString, gpui_kit::Point<gpui_kit::Pixels>, &mut Window, &mut App) + Send + Sync,
>;

/// The Markdown view of [`message_body`], without the Show more clip, for
/// text that changes as it is typed (the composer's preview).
pub fn markdown_body(
    id: impl Into<ElementId>,
    body: &str,
    image_sizes: &[(SharedString, u32, u32)],
    on_link: impl Fn(&SharedString, &mut Window, &mut App) + Clone + Send + Sync + 'static,
    on_link_menu: Option<LinkMenu>,
    cx: &App,
) -> MarkdownView {
    let custom = cx.try_global::<crate::emoji::CustomEmoji>();
    let is_custom = |name: &str| custom.is_some_and(|known| known.contains(name));
    let emoticons = crate::settings::SettingsStore::try_global(cx)
        .is_none_or(|store| store.read(cx).get().emoticons);
    let source = body_source_with(body, emoticons, &is_custom, &link_rules(cx));
    let source = resolve_channels(
        &source,
        cx.try_global::<ChannelNames>(),
        &ChannelMentions::default(),
    )
    .into();
    markdown_from_source(
        id,
        source,
        image_sizes,
        on_link,
        on_link_menu,
        &OwnMentions::default(),
        INLINE_IMAGE_MAX_WIDTH,
        cx,
    )
}

/// The Markdown view of a message whose source [`body_source`] made.
#[allow(clippy::too_many_arguments)]
fn markdown_from_source(
    id: impl Into<ElementId>,
    source: SharedString,
    image_sizes: &[(SharedString, u32, u32)],
    on_link: impl Fn(&SharedString, &mut Window, &mut App) + Clone + Send + Sync + 'static,
    on_link_menu: Option<LinkMenu>,
    own: &OwnMentions,
    image_width: f32,
    cx: &App,
) -> MarkdownView {
    // Table cells and headings are views of their own; they get the same
    // plugins and link handling as the message around them.
    let blocks = {
        let image_sizes = image_sizes.to_vec();
        let on_link = on_link.clone();
        let on_link_menu = on_link_menu.clone();
        let own = own.clone();
        MarkdownBlocks::new()
            .html_as_text()
            .inline(move |id, source, _, cx| {
                with_message_plugins(
                    markdown_with(id, source, MarkdownBlocks::new().html_as_text(), cx),
                    &image_sizes,
                    on_link.clone(),
                    on_link_menu.clone(),
                    &own,
                    image_width,
                )
            })
    };
    // Post text at the body step of the type scale, not gpuicn's default;
    // the line height stays relative so code blocks keep their own leading.
    let body = markdown_with(id, source, blocks, cx)
        .text_size(UiTheme::read(cx).text(crate::style::BODY.size))
        .line_height(gpui_kit::relative(
            crate::style::BODY.line / crate::style::BODY.size,
        ));
    // Mattermost does not render HTML in a message: `<b>` shows as the
    // text it is written as.
    with_message_plugins(body, image_sizes, on_link, on_link_menu, own, image_width)
}

/// `view` with a message's emoji, images, entity chips and link handling.
/// Inline images are at most `image_width` wide.
fn with_message_plugins(
    view: MarkdownView,
    image_sizes: &[(SharedString, u32, u32)],
    on_link: impl Fn(&SharedString, &mut Window, &mut App) + Clone + Send + Sync + 'static,
    on_link_menu: Option<LinkMenu>,
    own: &OwnMentions,
    image_width: f32,
) -> MarkdownView {
    let chip = on_link.clone();
    let own = own.clone();
    let image_link = on_link.clone();
    view
        // Custom emoji as images sized to the text, from sync's media cache
        // (#153); until one lands, and for names the server does not know,
        // the text stays `:name:`. System emoji come as their glyph. Each
        // shows itself large over its `:name:` on hover, as in Mattermost.
        .plugin(
            CustomEmojiImages::new("emoji", |name, _, cx| crate::emoji::custom_source(name, cx))
                .tooltips(true),
        )
        // Inline images come from outside the server through sync and
        // the media cache (#159), in the box the server measured. One
        // still waiting under "Load remote images: Ask" shows a
        // click-to-load placeholder; a loaded one opens its link. Up to
        // 500px tall, as Mattermost's inline images, and as wide as the
        // caller allows: an inline image is measured once, not against
        // the column, so the caller keeps it within a narrow pane.
        .plugin(
            MarkdownImages::new(|url, _, cx| crate::remote_images::source(url, cx))
                .max_size(image_width, INLINE_IMAGE_MAX_HEIGHT)
                .image_sizes(image_sizes.iter().cloned())
                .placeholder(|url, _, cx| crate::remote_images::placeholder(url, cx))
                .on_click(move |url, window, cx| image_link(url, window, cx)),
        )
        // Highlighted words: plain text with the mention fill, no link.
        .plugin(EntityLinks::new("mark").highlight(|_| true))
        .plugin(
            EntityLinks::new("matty")
                .on_click(move |target, window, cx| {
                    chip(&format!("matty:{target}").into(), window, cx)
                })
                .highlight(move |target| own.matches(target)),
        )
        // Where a link goes, as a browser's status bar or the desktop app's
        // corner shows it: link text can say anything. In a transcript the
        // line under the composer says it; anywhere else, a tooltip.
        .on_link_hover(|url, window, cx| crate::link_status::hover(url, window, cx))
        .link_tooltip(|url, window, cx| crate::link_status::link_tooltip(url, window, cx))
        // A right-click on a link opens its menu, never the link (#757);
        // a left or middle click, Enter or a tap opens it.
        .on_link_click(move |url, event, window, cx| match event {
            gpui_kit::ClickEvent::Mouse(click)
                if click.up.button == gpui_kit::MouseButton::Right =>
            {
                if let Some(menu) = &on_link_menu {
                    menu(url, click.up.position, window, cx);
                }
            }
            gpui_kit::ClickEvent::Mouse(click)
                if !matches!(
                    click.up.button,
                    gpui_kit::MouseButton::Left | gpui_kit::MouseButton::Middle
                ) => {}
            _ => on_link(url, window, cx),
        })
}

/// The widest an inline image shows, as an image attachment.
pub(crate) const INLINE_IMAGE_MAX_WIDTH: f32 = 480.;
const INLINE_IMAGE_MAX_HEIGHT: f32 = 500.;

/// What hovering a link says: the address it opens, with its escaped
/// letters shown as letters as browsers do and cut short in the middle when
/// long, or whom a `tel:` or `mailto:` link calls or writes to.
pub(crate) fn link_destination(url: &str) -> SharedString {
    const LONGEST: usize = 90;
    let url = &readable_url(url);
    if let Some(number) = url.strip_prefix("tel:") {
        return t!("link-call", number = number.to_string());
    }
    if let Some(address) = url.strip_prefix("mailto:") {
        let address = address.split('?').next().unwrap_or(address);
        return t!("link-email", address = address.to_string());
    }
    let chars: Vec<char> = url.chars().collect();
    if chars.len() <= LONGEST {
        return url.to_string().into();
    }
    let head: String = chars[..LONGEST * 2 / 3].iter().collect();
    let tail: String = chars[chars.len() - LONGEST / 3..].iter().collect();
    format!("{head}…{tail}").into()
}

/// `url` with its percent-escaped UTF-8 letters (`%C3%A9`) decoded, as a
/// browser's status line shows them; escaped ASCII (`%20`, `%2F`) stays, so
/// the address still reads as the one that opens, and so do escaped bytes
/// that make no letter. So does a character that shows nothing or reorders
/// the text around it (a zero-width space, a right-to-left override):
/// decoded, it could make the address read as another, so it shows
/// escaped, and is escaped when the URL has it raw.
fn readable_url(url: &str) -> String {
    let bytes = url.as_bytes();
    // The byte a `%XX` at `at` escapes, when it is a non-ASCII one.
    let escaped = |at: usize| {
        let hex = bytes.get(at + 1..at + 3)?;
        (bytes[at] == b'%' && hex.iter().all(u8::is_ascii_hexdigit))
            .then(|| u8::from_str_radix(std::str::from_utf8(hex).ok()?, 16).ok())
            .flatten()
            .filter(|byte| *byte >= 0x80)
    };
    let mut out = String::with_capacity(url.len());
    let mut at = 0;
    while at < bytes.len() {
        let mut run = Vec::new();
        let mut end = at;
        while let Some(byte) = escaped(end) {
            run.push(byte);
            end += 3;
        }
        if run.is_empty() {
            let Some(c) = url[at..].chars().next() else {
                break;
            };
            push_shown(&mut out, c);
            at += c.len_utf8();
            continue;
        }
        // The run, read once: its letters as letters, and each escape that
        // makes none, or a hidden character, as written.
        let escapes = |from: usize, len: usize| &url[at + from * 3..at + (from + len) * 3];
        let mut done = 0;
        for chunk in run.utf8_chunks() {
            for c in chunk.valid().chars() {
                if hidden(c) {
                    out.push_str(escapes(done, c.len_utf8()));
                } else {
                    out.push(c);
                }
                done += c.len_utf8();
            }
            out.push_str(escapes(done, chunk.invalid().len()));
            done += chunk.invalid().len();
        }
        at = end;
    }
    out
}

/// Pushes `c` onto `out`, escaped if it is [`hidden`].
fn push_shown(out: &mut String, c: char) {
    if hidden(c) {
        let mut utf8 = [0; 4];
        for byte in c.encode_utf8(&mut utf8).bytes() {
            out.push_str(&format!("%{byte:02X}"));
        }
    } else {
        out.push(c);
    }
}

/// Whether `c` draws nothing, or changes how the text around it reads,
/// without showing itself: controls, spaces other than ASCII's, and the
/// format and default-ignorable characters, the bidirectional controls
/// among them.
fn hidden(c: char) -> bool {
    if c.is_ascii() {
        return c.is_ascii_control();
    }
    c.is_control()
        || c.is_whitespace()
        || matches!(
            c,
            '\u{00AD}'
                | '\u{034F}'
                | '\u{0600}'..='\u{0605}'
                | '\u{061C}'
                | '\u{06DD}'
                | '\u{070F}'
                | '\u{08E2}'
                | '\u{115F}'
                | '\u{1160}'
                | '\u{17B4}'
                | '\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{3164}'
                | '\u{FE00}'..='\u{FE0F}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF0}'..='\u{FFFB}'
                | '\u{110BD}'
                | '\u{110CD}'
                | '\u{1BCA0}'..='\u{1BCA3}'
                | '\u{1D173}'..='\u{1D17A}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}

#[cfg(test)]
fn body_source(body: &str, emoticons: bool, is_custom: &dyn Fn(&str) -> bool) -> String {
    body_source_with(body, emoticons, is_custom, &[])
}

/// The issue-key rules (#1507) set on this computer.
fn link_rules(cx: &App) -> std::rc::Rc<[crate::settings::LinkRule]> {
    crate::settings::SettingsStore::try_global(cx)
        .map(|store| store.read(cx).get().link_rules.as_slice().into())
        .unwrap_or_else(|| std::rc::Rc::from([]))
}

/// `body` with its entities as links, read the way Mattermost shows it:
/// each typed line break stays a line break, and a code fence with text
/// after it (```` ``` #783 ````) closes an otherwise unclosed block, and
/// `**` with spaces just inside still makes bold. Other
/// clients send emoji as `:name:` text (#677): system ones become their
/// glyph, the custom ones `is_custom` knows an image, and unknown names
/// stay text. With `emoticons`, `:)` and the like show as emoji too.
/// Issue keys link by `rules` (#1507).
fn body_source_with(
    body: &str,
    emoticons: bool,
    is_custom: &dyn Fn(&str) -> bool,
    rules: &[crate::settings::LinkRule],
) -> String {
    let body = matty_markdown::close_fences_with_trailing_text(body);
    let (body, _) = matty_markdown::image_dimensions(&body);
    let body = if emoticons {
        matty_markdown::emoticons_as_emoji_codes(&body)
    } else {
        body
    };
    let body = matty_markdown::mattermost_strong(&body);
    let linked = matty_markdown::link_entities_and_emoji_in_source(
        &body,
        &|name| crate::emoji::lookup(name).is_some() || is_custom(name),
        &|name| crate::emoji::lookup(name).map(str::to_owned),
        &|glyph| crate::emoji::name_of(glyph).map(str::to_owned),
    );
    let linked = if rules.is_empty() {
        linked
    } else {
        let rules: Vec<(&str, &str)> = rules
            .iter()
            .map(|rule| (rule.prefix.as_str(), rule.url.as_str()))
            .collect();
        matty_markdown::link_keys_in_source(&linked, &rules)
    };
    matty_markdown::hard_line_breaks(&linked)
}

/// A body shown as typed, for the web app's "Enable post formatting" off:
/// Markdown punctuation is escaped so it reads literally, every line break
/// stays, and links still link.
fn plain_source(body: &str) -> String {
    let mut out = String::with_capacity(body.len() + body.len() / 8);
    let mut after_url = false;
    for (index, line) in body.split('\n').enumerate() {
        if index > 0 {
            // A backslash right after a URL would go into its link.
            out.push_str(if after_url { " \\\n" } else { "\\\n" });
        }
        // Leading spaces would make a code block: they stay as spaces that
        // Markdown does not read.
        let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
        let (lead, line) = line.split_at(indent);
        for c in lead.chars() {
            out.push_str(if c == '\t' {
                "\u{a0}\u{a0}\u{a0}\u{a0}"
            } else {
                "\u{a0}"
            });
        }
        for (at, word) in line.split(' ').enumerate() {
            if at > 0 {
                out.push(' ');
            }
            after_url = word.starts_with("http://") || word.starts_with("https://");
            if after_url {
                out.push_str(word);
                continue;
            }
            for c in word.chars() {
                // Colons stay, so :emoji: still shows.
                if c.is_ascii_punctuation() && c != ':' && c != '@' {
                    out.push('\\');
                }
                out.push(c);
            }
        }
    }
    out
}

/// What to do with the channel a link named, once found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
    /// The user is in it: open it.
    Open,
    /// A public channel the user is not in: offer to join.
    Join,
    /// A channel of a team the user is not on.
    OtherTeam,
    /// Private, archived, or otherwise not the user's to open.
    Closed,
}

/// Whether the user can open `channel` from a link: `member` says it is
/// in one of the user's teams' sidebars, `on_team` that the user is on its
/// team. A channel of another of the user's teams opens there, its team
/// shown first (#89).
pub fn opening(channel: &matty_api::models::Channel, member: bool, on_team: bool) -> Opening {
    if member {
        return Opening::Open;
    }
    if !on_team {
        return Opening::OtherTeam;
    }
    if channel.kind == "O" && channel.delete_at == 0 {
        Opening::Join
    } else {
        Opening::Closed
    }
}

/// A public channel a link named that the user is not in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JoinOffer {
    pub channel_id: SharedString,
    pub name: SharedString,
    /// The permalink's post, to jump to once joined.
    pub post: Option<SharedString>,
}

/// "You're not in #name": gpuicn's alert dialog, kept mounted while closed. `on_join`
/// runs when the user chooses Join.
pub fn join_dialog(
    handle: &DialogHandle,
    offer: Option<&JoinOffer>,
    on_join: impl Fn(&mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> impl IntoElement {
    let theme = UiTheme::read(cx).clone();
    let title = offer.map_or_else(
        || t!("link-join-title-unknown"),
        |offer| t!("link-join-title", name = offer.name.to_string()),
    );
    let what = if offer.is_some_and(|offer| offer.post.is_some()) {
        t!("link-join-post")
    } else {
        t!("link-join-channel")
    };
    let popup = dialog_popup("link.join.popup", t!("link-join"), cx)
        .child(dialog_title("link.join.title", cx).child(title))
        .child(dialog_description("link.join.description", cx).child(what))
        .child(
            div()
                .flex()
                .justify_end()
                .gap(theme.space(2.))
                .pt(theme.space(2.))
                .child(
                    alert_dialog_cancel("link.join.cancel")
                        .variant(ButtonVariant::Outline)
                        .label(t!("link-join-cancel")),
                )
                .child(alert_dialog_action("link.join.confirm").label(t!("link-join"))),
        );
    alert_dialog("link.join", handle, popup, window, cx).on_ok(move |_, window, cx| {
        on_join(window, cx);
        true
    })
}

/// Whether the switcher's query is a link worth offering to open.
pub fn looks_like_link(query: &str) -> bool {
    let query = query.trim();
    !query.contains(char::is_whitespace)
        && url::Url::parse(query).is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn hovering_a_link_says_where_it_goes() {
        use super::link_destination;
        assert_eq!(
            link_destination("https://example.com/a"),
            "https://example.com/a"
        );
        assert_eq!(link_destination("tel:+15550100"), "Call +15550100");
        assert_eq!(
            link_destination("mailto:ada@example.com?subject=Hi"),
            "Email ada@example.com"
        );
        assert_eq!(
            link_destination("https://example.com/caf%C3%A9?q=a%20b"),
            "https://example.com/café?q=a%20b"
        );
        let long = format!("https://example.com/{}", "a".repeat(200));
        let shown = link_destination(&long);
        assert_eq!(shown.chars().count(), 91);
        assert!(shown.starts_with("https://example.com/aaa") && shown.contains('…'));
    }

    /// A character that shows nothing or reorders the address around it
    /// stays escaped in the address a hovered link shows, and is escaped
    /// when the link has it raw, so the address cannot read as another.
    #[test]
    fn a_links_address_keeps_invisible_and_bidi_characters_escaped() {
        use super::link_destination;
        for (url, shown) in [
            // Right-to-left override: "…/%E2%80%AEexe.txt" would draw as "…/txt.exe".
            (
                "https://example.com/%E2%80%AEexe.txt",
                "https://example.com/%E2%80%AEexe.txt",
            ),
            // Right-to-left isolate, left-to-right mark, Arabic letter mark.
            (
                "https://example.com/%E2%81%A7a",
                "https://example.com/%E2%81%A7a",
            ),
            (
                "https://example.com/%E2%80%8Ea",
                "https://example.com/%E2%80%8Ea",
            ),
            ("https://example.com/%D8%9Ca", "https://example.com/%D8%9Ca"),
            // Zero-width space and joiner, word joiner, byte order mark.
            (
                "https://exa%E2%80%8Bmple.com.example.net/",
                "https://exa%E2%80%8Bmple.com.example.net/",
            ),
            (
                "https://example.com/a%E2%80%8Db",
                "https://example.com/a%E2%80%8Db",
            ),
            (
                "https://example.com/a%E2%81%A0b",
                "https://example.com/a%E2%81%A0b",
            ),
            (
                "https://example.com/a%EF%BB%BFb",
                "https://example.com/a%EF%BB%BFb",
            ),
            // A soft hyphen, a no-break space, a tag character.
            (
                "https://example.com/a%C2%ADb",
                "https://example.com/a%C2%ADb",
            ),
            (
                "https://example.com/a%C2%A0b",
                "https://example.com/a%C2%A0b",
            ),
            (
                "https://example.com/a%F3%A0%80%A1b",
                "https://example.com/a%F3%A0%80%A1b",
            ),
            // Raw in the link, they show escaped too.
            (
                "https://example.com/\u{202E}exe.txt",
                "https://example.com/%E2%80%AEexe.txt",
            ),
            (
                "https://exa\u{200B}mple.com/",
                "https://exa%E2%80%8Bmple.com/",
            ),
            // The letters around them still show as letters.
            (
                "https://example.com/caf%C3%A9%E2%80%8B",
                "https://example.com/café%E2%80%8B",
            ),
            (
                "https://example.com/%D7%A9%D7%9C%D7%95%D7%9D",
                "https://example.com/שלום",
            ),
        ] {
            assert_eq!(link_destination(url), shown, "{url}");
        }
    }

    /// Escaped bytes that make no letter stay as written, each read once,
    /// with the letters around them still decoded; a long run of them
    /// takes no longer than a short one, per byte.
    #[test]
    fn a_links_address_keeps_malformed_escapes_as_written() {
        use super::readable_url;
        for (url, shown) in [
            ("https://example.com/%FF", "https://example.com/%FF"),
            ("https://example.com/%ff%fe", "https://example.com/%ff%fe"),
            // A lone lead byte, a cut-short letter, a stray continuation.
            ("https://example.com/%C3", "https://example.com/%C3"),
            ("https://example.com/%E2%82", "https://example.com/%E2%82"),
            ("https://example.com/%A9b", "https://example.com/%A9b"),
            // Letters next to them still read as letters.
            ("https://example.com/%FF%C3%A9", "https://example.com/%FFé"),
            (
                "https://example.com/caf%c3%a9%E2%82x",
                "https://example.com/café%E2%82x",
            ),
            (
                "https://example.com/%C3%A9%FF%C3%A9",
                "https://example.com/é%FFé",
            ),
            // A hidden character among them stays escaped as written.
            (
                "https://example.com/%FF%e2%80%8b",
                "https://example.com/%FF%e2%80%8b",
            ),
            // Escaped ASCII, and a `%` that escapes nothing.
            (
                "https://example.com/%20%FF%2F%",
                "https://example.com/%20%FF%2F%",
            ),
            ("https://example.com/%ZZ%C3%A9", "https://example.com/%ZZé"),
        ] {
            assert_eq!(readable_url(url), shown, "{url}");
        }
        // Read from each escape in turn, a run this long took minutes.
        let long = format!("https://example.com/{}", "%FF".repeat(200_000));
        let started = std::time::Instant::now();
        assert_eq!(readable_url(&long), long);
        let mixed = format!("https://example.com/{}", "%FF%C3%A9".repeat(100_000));
        assert_eq!(
            readable_url(&mixed),
            format!("https://example.com/{}", "%FFé".repeat(100_000))
        );
        assert!(
            started.elapsed() < std::time::Duration::from_secs(5),
            "{:?}",
            started.elapsed()
        );
    }

    #[test]
    fn a_message_of_only_emoji_is_told_apart() {
        let known = |name: &str| ["tada", "partyparrot", "+1"].contains(&name);
        for body in [
            "🎉",
            " 🎉 🎉 ",
            ":tada:",
            ":tada::+1: 👍🏽",
            "❤️",
            "👨‍👩‍👧",
            "1️⃣",
            ":partyparrot:",
        ] {
            assert!(only_emoji(body, &known), "{body:?}");
        }
        for body in ["", "hi 🎉", "🎉!", ":nope:", "1", ":tada: ok"] {
            assert!(!only_emoji(body, &known), "{body:?}");
        }
    }

    use super::*;

    /// Mattermost puts "Edited" at the end of the last paragraph, or on a
    /// line of its own after a list or code.
    #[test]
    fn edited_goes_inside_a_last_paragraph_else_after() {
        assert_eq!(
            edited_source("Ship it\n".into(), false).as_ref(),
            "Ship it [edited](matty-edited:)"
        );
        assert_eq!(
            edited_source("Plan:\n- one\n- two".into(), false).as_ref(),
            "Plan:\n- one\n- two\n\n[edited](matty-edited:)"
        );
        // With Undo after it the source differs, so the text is laid out
        // again.
        assert_eq!(
            edited_source("Ship it\n".into(), true).as_ref(),
            "Ship it [edited](matty-edited:undo)"
        );
    }

    const SERVER: &str = "https://chat.example.com";

    /// Only the viewer's own mentions get the filled chip (as in
    /// Mattermost); `@here` and friends only when they notify the viewer.
    #[test]
    fn own_mentions_match_the_viewer_only() {
        let own = OwnMentions {
            username: "ada".into(),
            channel_wide: true,
            groups: Arc::from(["developers".to_owned()]),
            marks: Arc::from([]),
        };
        assert!(own.matches("//user/ada"));
        assert!(own.matches("//user/Developers"), "a group the viewer is in");
        assert!(!own.matches("//user/design-team"));
        assert!(own.matches("//user/Ada"));
        assert!(!own.matches("//user/sam"));
        assert!(!own.matches("//user/adam"));
        assert!(own.matches("//special/here"));
        assert!(!own.matches("//channel/ada"));
        let quiet = OwnMentions {
            channel_wide: false,
            ..own.clone()
        };
        assert!(!quiet.matches("//special/channel"));
        assert!(!OwnMentions::default().matches("//user/"));
    }

    #[test]
    fn keywords_and_the_first_name_are_marked_but_at_keywords_are_not() {
        let keys = matty_notify::MentionKeys {
            username: "ada".into(),
            first_name: Some("Ada".into()),
            keywords: vec!["deploy".into(), "@oncall".into()],
            highlight: vec!["incident".into()],
            ..Default::default()
        };
        let own = OwnMentions::of(&keys).with_marks(["staging*".to_owned()]);
        assert_eq!(&*own.marks, ["Ada", "deploy", "incident", "staging*"]);
    }
    const TEAMS: &[&str] = &["matty", "design-guild"];

    fn go(url: &str) -> LinkTarget {
        route(url, Some(SERVER), TEAMS)
    }

    #[test]
    fn entities() {
        assert_eq!(
            go("matty://channel/town-square"),
            LinkTarget::Channel {
                team: None,
                name: "town-square".into()
            }
        );
        assert_eq!(go("matty://user/ana"), LinkTarget::User("ana".into()));
        assert_eq!(
            go("matty://hashtag/release"),
            LinkTarget::Hashtag("release".into())
        );
        assert_eq!(go("matty://special/here"), LinkTarget::Nothing);
        assert_eq!(go("matty://emoji/tada"), LinkTarget::Nothing);
        assert_eq!(go("matty://user/"), LinkTarget::Nothing);
        assert_eq!(
            go("matty://add-to-channel/c1/u1,u2"),
            LinkTarget::AddToChannel {
                channel_id: "c1".into(),
                user_ids: vec!["u1".into(), "u2".into()],
            }
        );
        assert_eq!(go("matty://add-to-channel/c1/"), LinkTarget::Nothing);
    }

    #[test]
    fn permalinks_on_this_server() {
        let post = "8xk4f1qjtbyzjm7ffwz3ipk3ya";
        assert_eq!(
            go(&format!("{SERVER}/matty/pl/{post}")),
            LinkTarget::Permalink {
                team: "matty".into(),
                post_id: post.into()
            }
        );
        // Any team: the post id alone finds the post.
        assert_eq!(
            go(&format!("{SERVER}/elsewhere/pl/{post}?x=1#y")),
            LinkTarget::Permalink {
                team: "elsewhere".into(),
                post_id: post.into()
            }
        );
    }

    #[test]
    fn channel_and_message_urls() {
        assert_eq!(
            go(&format!("{SERVER}/design-guild/channels/reviews")),
            LinkTarget::Channel {
                team: Some("design-guild".into()),
                name: "reviews".into()
            }
        );
        assert_eq!(
            go(&format!("{SERVER}/matty/messages/@ana")),
            LinkTarget::User("ana".into())
        );
        // A team the user is not in: the browser shows it.
        let other = format!("{SERVER}/other/channels/reviews");
        assert_eq!(go(&other), LinkTarget::External(other.clone()));
    }

    #[test]
    fn a_server_under_a_path() {
        let server = "https://example.com/mattermost/";
        assert_eq!(
            route(
                "https://example.com/mattermost/matty/pl/abc123",
                Some(server),
                TEAMS
            ),
            LinkTarget::Permalink {
                team: "matty".into(),
                post_id: "abc123".into()
            }
        );
        let outside = "https://example.com/matty/pl/abc123";
        assert_eq!(
            route(outside, Some(server), TEAMS),
            LinkTarget::External(outside.into())
        );
    }

    #[test]
    fn everything_else_opens_in_the_browser() {
        for url in [
            "https://github.com/karyalabs/matty",
            "http://chat.example.com/matty/pl/abc",
            "https://chat.example.com:8443/matty/pl/abc",
            "https://chat.example.com/matty/pl/abc/extra",
            "https://chat.example.com/matty/pl/a%20b",
            "https://chat.example.com/matty",
            "mailto:ana@example.com",
        ] {
            assert_eq!(go(url), LinkTarget::External(url.into()), "{url}");
        }
        // Signed out: no server to compare with.
        let link = "https://chat.example.com/matty/pl/abc";
        assert_eq!(route(link, None, TEAMS), LinkTarget::External(link.into()));
    }

    #[test]
    fn openings() {
        let channel = |kind: &str, team: &str, delete_at: i64| matty_api::models::Channel {
            kind: kind.into(),
            team_id: team.into(),
            delete_at,
            ..Default::default()
        };
        let shown = true;
        assert_eq!(opening(&channel("O", "t1", 0), true, shown), Opening::Open);
        assert_eq!(opening(&channel("O", "t1", 0), false, shown), Opening::Join);
        // Another of the user's teams: open or join there.
        assert_eq!(opening(&channel("O", "t2", 0), true, shown), Opening::Open);
        assert_eq!(opening(&channel("O", "t2", 0), false, shown), Opening::Join);
        assert_eq!(
            opening(&channel("O", "t3", 0), false, false),
            Opening::OtherTeam
        );
        assert_eq!(
            opening(&channel("P", "t1", 0), false, shown),
            Opening::Closed
        );
        assert_eq!(
            opening(&channel("O", "t1", 5), false, shown),
            Opening::Closed
        );
        assert_eq!(opening(&channel("D", "", 0), false, shown), Opening::Closed);
    }

    #[test]
    fn plain_bodies_read_as_typed() {
        let parsed =
            |body: &str| matty_markdown::to_plain(&matty_markdown::parse(&plain_source(body)));
        assert_eq!(
            parsed("**bold** and `code`\n- not a list"),
            "**bold** and `code`\n- not a list"
        );
        assert_eq!(
            plain_source("see https://a.com/x_y"),
            "see https://a.com/x_y"
        );
        assert_eq!(
            plain_source("see https://a.com/x\nnext"),
            "see https://a.com/x \\\nnext"
        );
        assert!(!plain_source("    indented").starts_with(' '));
    }

    #[test]
    fn switcher_links() {
        assert!(looks_like_link("  https://chat.example.com/matty/pl/abc "));
        assert!(!looks_like_link("design"));
        assert!(!looks_like_link("https://a.com b"));
        assert!(!looks_like_link("ftp://a.com"));
    }

    #[test]
    fn system_emoji_show_as_named_glyphs() {
        let custom = |name: &str| name == "partyparrot";
        assert_eq!(
            body_source(
                ":clown_face: :+1_medium_skin_tone: :thumbsup: :partyparrot: :nope:",
                true,
                &custom
            ),
            "![🤡](emoji:clown_face) ![👍🏽](emoji:+1_medium_skin_tone) ![👍](emoji:thumbsup) \
             ![:partyparrot:](emoji:partyparrot) :nope:"
        );
    }

    #[test]
    fn emoticons_show_as_emoji_unless_turned_off() {
        assert_eq!(
            body_source("nice :) <3 `:)`", true, &|_| false),
            "nice ![🙂](emoji:slightly_smiling_face) ![❤️](emoji:heart) `:)`"
        );
        assert_eq!(body_source("nice :) <3", false, &|_| false), "nice :) <3");
    }

    #[test]
    fn bold_closed_on_the_next_line_is_bold() {
        assert_eq!(
            body_source("**Release notes\n** 1. Faster search", true, &|_| false),
            "**Release notes**  \n 1\\. Faster search"
        );
        assert_eq!(
            crate::channel::plain_text("**Release notes\n** 1. Faster search"),
            "Release notes\n1. Faster search"
        );
    }

    /// #788: a stored body's source is made once and handed back as the
    /// same string, until the custom emoji list changes.
    #[gpui_kit::test]
    fn a_bodys_source_is_made_once(cx: &mut gpui_kit::TestAppContext) {
        let emoji = crate::emoji::CustomEmoji::default();
        cx.update(|cx| cx.set_global(emoji.clone()));
        // Long enough to live on the heap rather than inline.
        let body: SharedString = format!("hi :partyparrot: {}", "and more ".repeat(8)).into();
        let (first, second) = cx.update(|cx| {
            (
                cached_source(&body, &ChannelMentions::default(), cx).0,
                cached_source(&body, &ChannelMentions::default(), cx).0,
            )
        });
        let single: SharedString = ":partyparrot:".into();
        assert!(!cx.update(|cx| cached_source(&single, &ChannelMentions::default(), cx).1));
        assert!(first.starts_with("hi :partyparrot: and more"));
        assert_eq!(
            first.as_ptr(),
            second.as_ptr(),
            "the same string, not a copy"
        );
        emoji.set(&[matty_api::models::Emoji {
            name: "partyparrot".into(),
            ..Default::default()
        }]);
        let third = cx.update(|cx| cached_source(&body, &ChannelMentions::default(), cx).0);
        assert!(cx.update(|cx| cached_source(&single, &ChannelMentions::default(), cx).1));
        assert!(third.starts_with("hi ![:partyparrot:](emoji:partyparrot) and more"));
    }

    /// As in Mattermost, `~name` links only to a channel the client knows:
    /// one in the sidebars, or one the server found the post mentions (a
    /// public channel the user is not in, one renamed or archived since).
    /// Anything else, "it took ~12 years", stays the text it was written as.
    #[gpui_kit::test]
    fn only_known_channels_link(cx: &mut gpui_kit::TestAppContext) {
        let names = ChannelNames::default();
        names.set(
            [
                ("town-square".to_owned(), "Town Square".to_owned()),
                ("off_topic".to_owned(), "Off-Topic".to_owned()),
            ]
            .into(),
        );
        cx.update(|cx| cx.set_global(names.clone()));
        let mentioned = ChannelMentions::named(&[("design-review", "Design Review")]);
        let source =
            |body: &str, mentioned: &ChannelMentions, cx: &mut gpui_kit::TestAppContext| {
                let body: SharedString = body.to_owned().into();
                cx.update(|cx| cached_source(&body, mentioned, cx).0.to_string())
            };
        let none = ChannelMentions::default();
        assert_eq!(
            source("it took ~12 years", &none, cx),
            "it took \\~12 years"
        );
        assert_eq!(
            source("see ~town-square. and ~off_topic!", &none, cx),
            "see [~Town Square](matty://channel/town-square). \
             and [~Off-Topic](matty://channel/off_topic)!"
        );
        assert_eq!(
            source("in ~design-review, not ~design", &mentioned, cx),
            "in [~Design Review](matty://channel/design-review), not \\~design"
        );
        assert_eq!(
            source("in ~design-review", &none, cx),
            "in \\~design-review",
            "the same text in a post that does not mention it"
        );
        assert_eq!(source("~~struck~~ and ~", &none, cx), "~~struck~~ and ~");
        // A channel the user joins links from then on.
        names.set([("design".to_owned(), "Design".to_owned())].into());
        assert_eq!(
            source("in ~design-review, not ~design", &mentioned, cx),
            "in [~Design Review](matty://channel/design-review), not \
             [~Design](matty://channel/design)"
        );
    }

    /// The composer's preview links a channel mention as the message will.
    #[gpui_kit::test]
    fn the_preview_links_only_known_channels(cx: &mut gpui_kit::TestAppContext) {
        let names = ChannelNames::default();
        names.set([("town-square".to_owned(), "Town Square".to_owned())].into());
        cx.update(|cx| cx.set_global(names));
        let source = cx.update(|cx| {
            resolve_channels(
                &body_source("~12 and ~town-square", true, &|_| false),
                cx.try_global::<ChannelNames>(),
                &ChannelMentions::default(),
            )
        });
        assert_eq!(
            source,
            "\\~12 and [~Town Square](matty://channel/town-square)"
        );
    }

    /// The server's `channel_mentions`, by name, with their display names.
    #[test]
    fn a_posts_channel_mentions_come_from_the_server() {
        let post = |props: serde_json::Value| matty_api::models::Post {
            props: serde_json::from_value(props).expect("props are an object"),
            ..Default::default()
        };
        assert_eq!(
            ChannelMentions::of(&post(serde_json::json!({
                "channel_mentions": {
                    "release-notes": {"display_name": "Release Notes", "team_name": "core"},
                    "Old-Name": "Old Name",
                }
            }))),
            ChannelMentions::named(
                &[("old-name", "Old Name"), ("release-notes", "Release Notes"),]
            )
        );
        assert_eq!(
            ChannelMentions::of(&post(serde_json::json!({"from_webhook": "true"}))),
            ChannelMentions::default()
        );
    }

    /// A message body drawing one Markdown image, for the tests below.
    struct Body;

    impl gpui_kit::Render for Body {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            use gpui_kit::{ParentElement as _, Styled as _};
            gpui_kit::div().w(gpui_kit::px(800.)).child(message_body(
                "body",
                &"![chart](https://cdn.example.com/chart.png)".into(),
                &[("https://cdn.example.com/chart.png".into(), 1200, 600)],
                |_, _, _| {},
                None,
                &OwnMentions::default(),
                None,
                &ChannelMentions::default(),
                INLINE_IMAGE_MAX_WIDTH,
                cx,
            ))
        }
    }

    /// A transcript of a message that is one link, a message of plain text
    /// and an image, and the line under its composer that shows where a
    /// hovered link goes; a dialog over the transcript with a link in its
    /// preview, and a preview under the line with another.
    struct LinkPane {
        status: gpui_kit::Entity<crate::link_status::LinkStatus>,
    }

    impl gpui_kit::Render for LinkPane {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            use gpui_kit::prelude::FluentBuilder as _;
            use gpui_kit::{InteractiveElement as _, ParentElement as _, Styled as _};
            let message = |id: &'static str, body: &str, cx: &mut gpui_kit::Context<Self>| {
                gpui_kit::div()
                    .w(gpui_kit::px(800.))
                    .debug_selector(move || id.into())
                    .child(message_body(
                        id,
                        &body.to_string().into(),
                        &[],
                        |_, _, _| {},
                        None,
                        &OwnMentions::default(),
                        None,
                        &ChannelMentions::default(),
                        INLINE_IMAGE_MAX_WIDTH,
                        cx,
                    ))
            };
            gpui_kit::div()
                .size_full()
                .flex()
                .flex_col()
                .relative()
                .child(
                    gpui_kit::div()
                        .flex_1()
                        .relative()
                        .child(self.status.read(cx).area())
                        .map(|pane| {
                            pane.child(message(
                                "link-message",
                                "[the release notes](https://example.com/caf%C3%A9/notes)",
                                cx,
                            ))
                            .child(message(
                                "text-message",
                                "Another message, with plain words in it.",
                                cx,
                            ))
                            .child(
                                gpui_kit::div()
                                    .w(gpui_kit::px(200.))
                                    .h(gpui_kit::px(100.))
                                    .debug_selector(|| "image".into()),
                            )
                        }),
                )
                .child(
                    gpui_kit::div()
                        .h(gpui_kit::px(20.))
                        .relative()
                        .debug_selector(|| "line-under-composer".into())
                        .child(self.status.clone()),
                )
                .child(message(
                    "preview-message",
                    "[the preview's link](https://example.com/preview)",
                    cx,
                ))
                .child(
                    gpui_kit::div()
                        .absolute()
                        .top(gpui_kit::px(0.))
                        .right(gpui_kit::px(0.))
                        .w(gpui_kit::px(300.))
                        .h(gpui_kit::px(200.))
                        .id("dialog")
                        .occlude()
                        .child(message(
                            "dialog-message",
                            "[the dialog's link](https://example.com/dialog)",
                            cx,
                        )),
                )
        }
    }

    /// As browsers do, hovering a link shows where it goes at the bottom
    /// left, on the line under the composer, and moving off it takes it
    /// away: onto another message's text, onto an image, or out of the
    /// transcript. A scroll does too (`link_status`'s own test).
    #[gpui_kit::test]
    fn hovering_a_link_shows_its_address_under_the_composer(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let (_, cx) = link_pane(cx);
        let draw = |cx: &mut gpui_kit::VisualTestContext| {
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
        };
        let shown = |at: gpui_kit::Point<gpui_kit::Pixels>,
                     cx: &mut gpui_kit::VisualTestContext| {
            cx.simulate_mouse_move(at, None, Default::default());
            draw(cx);
            cx.debug_bounds("link-status")
        };
        let size = cx.update(|window, _| window.viewport_size());
        let away = gpui_kit::point(gpui_kit::px(900.), size.height / 2.);
        assert!(shown(away, cx).is_none());
        let link_message = cx.debug_bounds("link-message").unwrap();
        let link = gpui_kit::point(
            link_message.left() + gpui_kit::px(20.),
            link_message.center().y,
        );
        let text = cx.debug_bounds("text-message").unwrap().center();
        let image = cx.debug_bounds("image").unwrap().center();

        let pill = shown(link, cx).expect("the link's address shows");
        let line = cx.debug_bounds("line-under-composer").unwrap();
        assert_eq!(pill.left(), line.left(), "{pill:?} on {line:?}");
        assert_eq!((pill.top(), pill.bottom()), (line.top(), line.bottom()));
        assert!(
            pill.size.width < line.size.width,
            "the line's end stays clear"
        );

        assert!(shown(text, cx).is_none(), "onto another message's text");
        assert!(shown(link, cx).is_some());
        assert!(shown(image, cx).is_none(), "onto an image");
        assert!(shown(link, cx).is_some());
        assert!(shown(away, cx).is_none(), "out of the transcript");
        assert!(shown(link, cx).is_some());
    }

    fn link_pane(
        cx: &mut gpui_kit::TestAppContext,
    ) -> (gpui_kit::Entity<LinkPane>, &mut gpui_kit::VisualTestContext) {
        use gpui_kit::AppContext as _;
        cx.add_window_view(|window, cx| LinkPane {
            status: cx.new(|cx| crate::link_status::LinkStatus::new(window, cx)),
        })
    }

    /// A link outside the transcript keeps its tooltip, as no line says
    /// where it goes: in a dialog's preview drawn over the transcript (as
    /// Channel settings'), or in a preview elsewhere. One in the
    /// transcript has the line instead.
    #[gpui_kit::test]
    fn a_link_outside_a_transcript_keeps_its_tooltip(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let (_, cx) = link_pane(cx);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        // Hovers the link at the start of `message`: (the line, a tooltip).
        let hover = |message: &'static str, cx: &mut gpui_kit::VisualTestContext| {
            let away = gpui_kit::point(gpui_kit::px(900.), gpui_kit::px(260.));
            cx.simulate_mouse_move(away, None, Default::default());
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            let bounds = cx.debug_bounds(message).expect("the message is drawn");
            let at = gpui_kit::point(bounds.left() + gpui_kit::px(20.), bounds.center().y);
            cx.simulate_mouse_move(at, None, Default::default());
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            cx.executor()
                .advance_clock(std::time::Duration::from_millis(1000));
            cx.run_until_parked();
            cx.update(|window, cx| window.draw(cx).clear(cx));
            (
                cx.debug_bounds("link-status").is_some(),
                cx.debug_bounds("tooltip-label").is_some(),
            )
        };
        assert_eq!(
            hover("link-message", cx),
            (true, false),
            "in the transcript"
        );
        assert_eq!(
            hover("dialog-message", cx),
            (false, true),
            "in a dialog over it"
        );
        assert_eq!(hover("preview-message", cx), (false, true), "in a preview");
    }

    /// A message with an emoji, for the test below.
    struct Emoji;

    impl gpui_kit::Render for Emoji {
        fn render(
            &mut self,
            _: &mut gpui_kit::Window,
            cx: &mut gpui_kit::Context<Self>,
        ) -> impl gpui_kit::IntoElement {
            use gpui_kit::{ParentElement as _, Styled as _};
            gpui_kit::div().w(gpui_kit::px(800.)).child(message_body(
                "body",
                &"Shipping it :tada: today".into(),
                &[],
                |_, _, _| {},
                None,
                &OwnMentions::default(),
                None,
                &ChannelMentions::default(),
                INLINE_IMAGE_MAX_WIDTH,
                cx,
            ))
        }
    }

    /// As in Mattermost, hovering an emoji in a message shows it large
    /// over its `:name:`.
    #[gpui_kit::test]
    fn hovering_an_emoji_names_it(cx: &mut gpui_kit::TestAppContext) {
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
        });
        let window = cx.add_window(|_, _| Emoji);
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let emoji = cx
            .debug_bounds("markdown-emoji-tada")
            .expect("the emoji is drawn as one");
        assert!(cx.debug_bounds("anchored-tooltip").is_none());
        cx.simulate_mouse_move(emoji.center(), None, Default::default());
        cx.executor()
            .advance_clock(std::time::Duration::from_millis(550));
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
        assert!(cx.debug_bounds("anchored-tooltip").is_some());
    }

    /// #159: under "Load remote images: Ask" an inline image is a
    /// click-to-load placeholder in the box the server measured, and a
    /// click loads it.
    #[gpui_kit::test]
    fn an_inline_image_waits_in_its_own_box(cx: &mut gpui_kit::TestAppContext) {
        let fetched = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
        let log = fetched.clone();
        cx.update(|cx| {
            crate::ui::theme::init(cx);
            crate::settings::SettingsStore::init(None, cx);
            cx.set_global(crate::remote_images::RemoteImages::new(
                std::rc::Rc::new(move |url: &str| log.borrow_mut().push(url.to_owned())),
                true,
            ));
        });
        let window = cx.add_window(|_, _| Body);
        let mut cx = gpui_kit::VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let placeholder = cx
            .debug_bounds("markdown-image-placeholder")
            .expect("a placeholder, not the alt text");
        // 1200 by 600, scaled to fit 480 by 500.
        assert_eq!(
            (placeholder.size.width, placeholder.size.height),
            (gpui_kit::px(480.), gpui_kit::px(240.))
        );
        assert!(fetched.borrow().is_empty(), "nothing loads on its own");
        cx.simulate_click(placeholder.center(), Default::default());
        assert_eq!(*fetched.borrow(), ["https://cdn.example.com/chart.png"]);
    }
}
