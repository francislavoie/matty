//! Entities as `matty://` links in the Markdown source itself, for a view
//! that parses Markdown on its own (the gpuicn rich text view, PLAN §6.8).
//!
//! [`link_entities`](crate::link_entities) rewrites the AST; this rewrites
//! the text, so `@ana` becomes `[@ana](matty://user/ana)` and everything else
//! stays byte for byte as written. The same rules decide what is an entity:
//! text inside code, links, images and bare URLs is left alone.

use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag, TagEnd};

use crate::autolink::link_spans;
use crate::entities::find;
use crate::parse::options;

/// The tables and code blocks of a message, each as written in the
/// source, for a view wide enough to read them (#1664). Ones inside a
/// list or quote count too.
pub fn wide_blocks(text: &str) -> Vec<String> {
    let mut blocks = Vec::new();
    let mut open: Option<usize> = None;
    let mut depth = 0usize;
    for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
        match event {
            Event::Start(Tag::Table(_) | Tag::CodeBlock(_)) => {
                if depth == 0 {
                    open = Some(range.start);
                }
                depth += 1;
            }
            Event::End(TagEnd::Table | TagEnd::CodeBlock) => {
                depth = depth.saturating_sub(1);
                if depth == 0
                    && let Some(start) = open.take()
                    && let Some(block) = text.get(start..range.end)
                {
                    blocks.push(block.trim_end().to_string());
                }
            }
            _ => {}
        }
    }
    blocks
}

/// The code blocks of a message (#1755): each one's language, the first
/// word of a fence's info string when it has one, and its contents
/// without the fences.
pub fn code_blocks(text: &str) -> Vec<(Option<String>, String)> {
    let mut blocks = Vec::new();
    let mut open: Option<(Option<String>, String)> = None;
    for event in Parser::new_ext(text, options()) {
        match event {
            Event::Start(Tag::CodeBlock(kind)) => {
                let language = match kind {
                    pulldown_cmark::CodeBlockKind::Fenced(info) => info
                        .split_whitespace()
                        .next()
                        .map(|word| word.to_lowercase()),
                    pulldown_cmark::CodeBlockKind::Indented => None,
                };
                open = Some((language, String::new()));
            }
            Event::Text(code) => {
                if let Some((_, body)) = open.as_mut() {
                    body.push_str(&code);
                }
            }
            Event::End(TagEnd::CodeBlock) => {
                if let Some(block) = open.take() {
                    blocks.push(block);
                }
            }
            _ => {}
        }
    }
    blocks
}

/// Issue keys as links (#1507): for each `(prefix, url)` rule, `PROJ-123`
/// (the prefix, then digits, as a whole word) becomes `[PROJ-123](url)`
/// with `{id}` in `url` the digits and `{key}` the whole key. Text in
/// code, links, images and bare URLs stays as it is.
pub fn link_keys_in_source(text: &str, rules: &[(&str, &str)]) -> String {
    if rules.is_empty() || !rules.iter().any(|(prefix, _)| text.contains(prefix)) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for run in text_runs(text) {
        let run_text = &text[run.clone()];
        let urls = link_spans(run_text);
        for (range, replacement) in find_key_replacements(run_text, rules, &urls, &[]) {
            out.push_str(&text[copied..run.start + range.start]);
            out.push_str(&replacement);
            copied = run.start + range.end;
        }
    }
    out.push_str(&text[copied..]);
    out
}

fn find_key_replacements(
    run_text: &str,
    rules: &[(&str, &str)],
    urls: &[Range<usize>],
    taken_spans: &[Range<usize>],
) -> Vec<(Range<usize>, String)> {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let mut out = Vec::new();
    let mut at = 0;
    while at < run_text.len() {
        let found = rules.iter().find_map(|(prefix, url)| {
            let rest = run_text[at..].strip_prefix(prefix)?;
            let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
            (digits > 0).then(|| (prefix.len() + digits, prefix.len(), *url))
        });
        let before_ok = !run_text[..at].chars().next_back().is_some_and(word);
        let Some((len, prefix_len, url)) = found.filter(|_| before_ok) else {
            at += run_text[at..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        let end = at + len;
        let overlaps = urls.iter().any(|span| at < span.end && span.start < end)
            || taken_spans
                .iter()
                .any(|span| at < span.end && span.start < end);
        if overlaps || run_text[end..].chars().next().is_some_and(word) {
            at = end;
            continue;
        }
        let key = &run_text[at..end];
        let id = &key[prefix_len..];
        let mut replacement = String::with_capacity(key.len() + url.len() + 4);
        replacement.push('[');
        replacement.push_str(&key.replace('_', "\\_"));
        replacement.push_str("](");
        replacement.push_str(&url.replace("{id}", id).replace("{key}", key));
        replacement.push(')');
        out.push((at..end, replacement));
        at = end;
    }
    out
}

/// `text` with its mentions, channels and hashtags written as Markdown links
/// to their `matty://` URLs, and the emoji `is_emoji` knows as
/// `![:name:](emoji:name)` images, the form gpuicn's `CustomEmoji` draws.
pub fn link_entities_in_source(text: &str, is_emoji: &dyn Fn(&str) -> bool) -> String {
    link_entities_and_emoji_in_source(text, is_emoji, &|_| None, &|_| None)
}

fn has_entity_trigger(text: &str) -> bool {
    text.as_bytes()
        .iter()
        .any(|&b| matches!(b, b'@' | b'~' | b'#' | b':'))
}

fn collect_entity_and_glyph_spans(
    text: &str,
    run: &Range<usize>,
    urls: &[Range<usize>],
    is_emoji: &dyn Fn(&str) -> bool,
    glyph: &dyn Fn(&str) -> Option<String>,
    glyph_name: &dyn Fn(&str) -> Option<String>,
) -> Vec<(Range<usize>, String)> {
    let run_text = &text[run.clone()];
    let mut spans: Vec<(Range<usize>, String)> = Vec::new();
    if has_entity_trigger(run_text) {
        for entity in find(run_text, is_emoji) {
            if urls
                .iter()
                .any(|url| entity.start < url.end && url.start < entity.end)
            {
                continue;
            }
            // `\@ana`: the writer escaped it, so it stays text.
            if text[..run.start + entity.start].ends_with('\\') {
                continue;
            }
            let written = &run_text[entity.start..entity.end];
            let emoji = entity.url.strip_prefix("matty://emoji/");
            let replacement = match (emoji, emoji.and_then(glyph)) {
                (Some(name), Some(glyph)) => format!("![{glyph}](emoji:{name})"),
                (Some(name), None) => format!("![{}](emoji:{name})", escaped(written)),
                (None, _) => format!("[{}]({})", escaped(written), entity.url),
            };
            spans.push((entity.start..entity.end, replacement));
        }
    }
    if !run_text.is_ascii() {
        let taken = |at: usize| {
            spans.iter().any(|(span, _)| span.contains(&at))
                || urls.iter().any(|url| url.contains(&at))
        };
        let mut glyphs = Vec::new();
        let mut from = 0;
        while let Some((at, found, name)) = next_glyph(run_text, from, glyph_name) {
            from = at + found.len();
            if !taken(at) {
                glyphs.push((at..from, format!("![{found}](emoji:{name})")));
            }
        }
        spans.extend(glyphs);
    }
    spans.sort_by_key(|(span, _)| span.start);
    spans
}

/// [`link_entities_in_source`], with system emoji drawn from the font
/// rather than as images, but still as `![🤡](emoji:clown_face)` images so
/// the application can name each on hover: the `:clown_face:` codes
/// `glyph` knows (`is_emoji` must know them too), and the 🤡 glyphs typed
/// as they are that `glyph_name` names.
pub fn link_entities_and_emoji_in_source(
    text: &str,
    is_emoji: &dyn Fn(&str) -> bool,
    glyph: &dyn Fn(&str) -> Option<String>,
    glyph_name: &dyn Fn(&str) -> Option<String>,
) -> String {
    if text.is_ascii() && !has_entity_trigger(text) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for run in text_runs(text) {
        let run_text = &text[run.clone()];
        let urls = link_spans(run_text);
        let spans = collect_entity_and_glyph_spans(text, &run, &urls, is_emoji, glyph, glyph_name);
        for (span, replacement) in spans {
            out.push_str(&text[copied..run.start + span.start]);
            out.push_str(&replacement);
            copied = run.start + span.end;
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// Runs Mattermost's full source rewrite pipeline (`close_fences_with_trailing_text`,
/// `image_dimensions`, optional `emoticons_as_emoji_codes`, `mattermost_strong`,
/// then a single `pulldown_cmark` pass for entities, emoji, issue-key links, and
/// hard line breaks / numbered-list splits).
pub fn rewrite_source(
    text: &str,
    emoticons: bool,
    is_emoji: &dyn Fn(&str) -> bool,
    glyph: &dyn Fn(&str) -> Option<String>,
    glyph_name: &dyn Fn(&str) -> Option<String>,
    key_rules: &[(&str, &str)],
) -> String {
    let body = crate::flavor::close_fences_with_trailing_text(text);
    let (body, _) = crate::flavor::image_dimensions(&body);
    let body = if emoticons {
        emoticons_as_emoji_codes(&body)
    } else {
        body
    };
    let body = crate::flavor::mattermost_strong(&body);
    let check_keys =
        !key_rules.is_empty() && key_rules.iter().any(|(prefix, _)| body.contains(prefix));
    let check_entities = !body.is_ascii() || has_entity_trigger(&body);
    let check_breaks = body.contains('\n') || body.contains('\r');
    if !check_keys && !check_entities && !check_breaks {
        return body;
    }

    let (mut runs, mut soft_breaks, numbered_lines) = collect_runs_breaks_and_splits(&body);
    let split = if numbered_lines.is_empty() {
        None
    } else {
        crate::flavor::split_numbered_lines(&body, &numbered_lines)
    };
    let body = match split {
        Some(split) => {
            let (new_runs, new_breaks, _) = collect_runs_breaks_and_splits(&split);
            runs = new_runs;
            soft_breaks = new_breaks;
            split
        }
        None => body,
    };

    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    if check_entities || check_keys {
        for run in &runs {
            let run_text = &body[run.clone()];
            let urls = link_spans(run_text);
            let mut spans = if check_entities {
                collect_entity_and_glyph_spans(&body, run, &urls, is_emoji, glyph, glyph_name)
            } else {
                Vec::new()
            };
            if check_keys
                && key_rules
                    .iter()
                    .any(|(prefix, _)| run_text.contains(prefix))
            {
                let taken: Vec<Range<usize>> = spans.iter().map(|(span, _)| span.clone()).collect();
                spans.extend(find_key_replacements(run_text, key_rules, &urls, &taken));
            }
            for (span, replacement) in spans {
                edits.push((run.start + span.start..run.start + span.end, replacement));
            }
        }
    }
    for at in soft_breaks {
        edits.push((at..at, "  ".to_owned()));
    }
    if edits.is_empty() {
        return body;
    }
    edits.sort_by_key(|(range, _)| (range.start, range.end));

    let mut out = String::with_capacity(body.len() + edits.len() * 8);
    let mut copied = 0;
    for (range, replacement) in edits {
        if range.start < copied {
            continue;
        }
        out.push_str(&body[copied..range.start]);
        out.push_str(&replacement);
        copied = range.end;
    }
    out.push_str(&body[copied..]);
    out
}

fn collect_runs_breaks_and_splits(text: &str) -> (Vec<Range<usize>>, Vec<usize>, Vec<usize>) {
    let mut runs = Vec::new();
    let mut current: Option<(Range<usize>, String)> = None;
    let mut inside = 0usize;
    let mut in_image = 0usize;
    let mut label_depth = 0usize;
    let mut soft_breaks = Vec::new();
    let mut numbered_lines = Vec::new();
    let finish = |run: Option<(Range<usize>, String)>, runs: &mut Vec<Range<usize>>| {
        if let Some((range, decoded)) = run
            && text[range.clone()] == decoded
        {
            runs.push(range);
        }
    };
    for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
        match event {
            Event::Text(decoded) if inside == 0 => match &mut current {
                Some((run, joined)) if run.end == range.start => {
                    run.end = range.end;
                    joined.push_str(&decoded);
                }
                _ => {
                    finish(current.take(), &mut runs);
                    current = Some((range, decoded.into_string()));
                }
            },
            other => {
                finish(current.take(), &mut runs);
                match other {
                    Event::Start(Tag::Image { .. }) => {
                        inside += 1;
                        in_image += 1;
                        label_depth += 1;
                    }
                    Event::End(TagEnd::Image) => {
                        inside = inside.saturating_sub(1);
                        in_image = in_image.saturating_sub(1);
                        label_depth = label_depth.saturating_sub(1);
                    }
                    Event::Start(Tag::Link { .. }) => {
                        inside += 1;
                        label_depth += 1;
                    }
                    Event::End(TagEnd::Link) => {
                        inside = inside.saturating_sub(1);
                        label_depth = label_depth.saturating_sub(1);
                    }
                    Event::Start(Tag::CodeBlock(_)) => inside += 1,
                    Event::End(TagEnd::CodeBlock) => inside = inside.saturating_sub(1),
                    Event::SoftBreak => {
                        if in_image == 0
                            && let Some(newline) = text[range.clone()].find(['\n', '\r'])
                        {
                            soft_breaks.push(range.start + newline);
                        }
                        if label_depth == 0
                            && let Some(newline) = text[range.clone()].find('\n')
                        {
                            let line = range.start + newline + 1;
                            if crate::flavor::starts_numbered_item(&text[line..]) {
                                numbered_lines.push(line);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    finish(current.take(), &mut runs);
    (runs, soft_breaks, numbered_lines)
}

/// The longest emoji ZWJ sequence, in code points, that a glyph is looked
/// up by (a family with skin tones).
const LONGEST_GLYPH: usize = 12;

/// The first emoji glyph in `text` from byte `from` that `glyph_name`
/// names, with where it starts and its name: the longest sequence it
/// knows, so 👍🏽 is one emoji and not 👍 then a tone.
fn next_glyph<'a>(
    text: &'a str,
    from: usize,
    glyph_name: &dyn Fn(&str) -> Option<String>,
) -> Option<(usize, &'a str, String)> {
    let rest = &text[from..];
    for (offset, c) in rest.char_indices() {
        // Letters of any script, spaces and ASCII are never emoji on their
        // own, and skipping them keeps long messages cheap.
        if c.is_ascii() || c.is_alphanumeric() || c.is_whitespace() {
            continue;
        }
        let at = from + offset;
        let ends: Vec<usize> = text[at..]
            .char_indices()
            .skip(1)
            .map(|(end, _)| at + end)
            .chain(std::iter::once(text.len()))
            .take(LONGEST_GLYPH)
            .collect();
        for &end in ends.iter().rev() {
            let found = &text[at..end];
            // ©, ™ or ↔ alone are text unless U+FE0F asks for the emoji.
            let symbol = found.chars().count() == 1 && u32::from(c) < 0x1f000;
            if !symbol && let Some(name) = glyph_name(found) {
                return Some((at, found, name));
            }
        }
    }
    None
}

/// `text` as literal inline Markdown: each character that could start or
/// end emphasis, code, a link, strikethrough, math, an entity or HTML is
/// escaped with a backslash, so a name written inside `**…**` stays that
/// name, in bold.
pub fn escape_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(
            c,
            '\\' | '*' | '_' | '`' | '[' | ']' | '~' | '<' | '&' | '$'
        ) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `text` with the characters that would end or mark up a link's label
/// escaped.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if matches!(c, '\\' | '*' | '_' | '[' | ']' | '`') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// `source` with each `~name` channel link that [`link_entities_in_source`]
/// wrote resolved against the channels `display_name` knows, as Mattermost
/// resolves a channel mention: a known channel's link labeled `~Display
/// Name`, and an unknown name back to the text it was written as, so "it
/// took ~12 years" keeps its `~12` (with the tilde escaped, so it starts no
/// strikethrough). A link the writer labeled themselves stays as it is.
pub fn resolve_channel_links(
    source: &str,
    display_name: &dyn Fn(&str) -> Option<String>,
) -> String {
    const TARGET: &str = "](matty://channel/";
    let mut out = String::with_capacity(source.len());
    let mut copied = 0;
    let mut from = 0;
    while let Some(found) = source[from..].find(TARGET) {
        let close = from + found;
        let name_start = close + TARGET.len();
        from = name_start;
        let Some(name_len) = source[name_start..].find(')') else {
            break;
        };
        let name = &source[name_start..name_start + name_len];
        let Some(open) = source[copied..close].rfind("[~").map(|at| copied + at) else {
            continue;
        };
        let label = &source[open + 2..close];
        if label.is_empty()
            || !label
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '\\'))
        {
            continue;
        }
        out.push_str(&source[copied..open]);
        match display_name(name) {
            Some(shown) => {
                out.push_str("[~");
                for c in shown.chars() {
                    if matches!(c, '\\' | '*' | '_' | '[' | ']' | '`' | '<' | '>' | '~') {
                        out.push('\\');
                    }
                    out.push(c);
                }
                copied = close;
            }
            None => {
                out.push_str("\\~");
                out.push_str(label);
                copied = name_start + name_len + 1;
                from = copied;
            }
        }
    }
    out.push_str(&source[copied..]);
    out
}

/// `text` (Markdown source) with each of `words` written as a link to
/// `mark:`, for a view to draw highlighted: the reader's keywords in a
/// message, or the terms of a search among its results. A word matches
/// whole and in any case; one ending in `*` matches as a prefix, and one
/// with spaces matches as a phrase. Text inside code, links (mentions
/// included), images and bare URLs is left alone.
pub fn mark_words_in_source(text: &str, words: &[String]) -> String {
    let words: Vec<(Vec<char>, bool)> = words
        .iter()
        .filter_map(|word| {
            let (word, prefix) = match word.strip_suffix('*') {
                Some(stem) => (stem, true),
                None => (word.as_str(), false),
            };
            let chars: Vec<char> = word.trim().chars().flat_map(char::to_lowercase).collect();
            (!chars.is_empty()).then_some((chars, prefix))
        })
        .collect();
    if words.is_empty() {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut copied = 0;
    for run in text_runs(text) {
        let run_text = &text[run.clone()];
        let urls = link_spans(run_text);
        for found in word_matches(run_text, &words) {
            if urls
                .iter()
                .any(|url| found.start < url.end && url.start < found.end)
            {
                continue;
            }
            let start = run.start + found.start;
            let end = run.start + found.end;
            out.push_str(&text[copied..start]);
            out.push('[');
            for c in text[start..end].chars() {
                if matches!(c, '\\' | '*' | '_' | '[' | ']' | '`') {
                    out.push('\\');
                }
                out.push(c);
            }
            out.push_str("](mark:)");
            copied = end;
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// The byte ranges in `text` where one of `words` (lowercase, and whether
/// each is a prefix) stands as a word, earliest first, without overlaps;
/// at one place the longest match wins.
fn word_matches(text: &str, words: &[(Vec<char>, bool)]) -> Vec<Range<usize>> {
    if text.is_ascii()
        && words
            .iter()
            .all(|(chars, _)| chars.iter().all(char::is_ascii))
    {
        return word_matches_ascii(text.as_bytes(), words);
    }
    let word_char = |c: char| c.is_alphanumeric() || c == '_';
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let mut found = Vec::new();
    let mut at = 0;
    while at < chars.len() {
        let starts = at == 0 || !word_char(chars[at - 1].1);
        let longest = starts
            .then(|| {
                words
                    .iter()
                    .filter_map(|(word, prefix)| {
                        let end = at + word.len();
                        let matched = chars.get(at..end)?.iter().zip(word).all(|((_, c), w)| {
                            let mut lower = c.to_lowercase();
                            lower.next() == Some(*w) && lower.next().is_none()
                        });
                        if !matched {
                            return None;
                        }
                        let mut end = end;
                        if *prefix {
                            while chars.get(end).is_some_and(|(_, c)| word_char(*c)) {
                                end += 1;
                            }
                        } else if chars.get(end).is_some_and(|(_, c)| word_char(*c)) {
                            return None;
                        }
                        Some(end)
                    })
                    .max()
            })
            .flatten();
        match longest {
            Some(end) => {
                let byte_end = chars.get(end).map_or(text.len(), |(index, _)| *index);
                found.push(chars[at].0..byte_end);
                at = end;
            }
            None => at += 1,
        }
    }
    found
}

fn word_matches_ascii(bytes: &[u8], words: &[(Vec<char>, bool)]) -> Vec<Range<usize>> {
    let word_byte = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let mut found = Vec::new();
    let mut at = 0usize;
    while at < bytes.len() {
        let starts = at == 0 || !word_byte(bytes[at - 1]);
        let longest = starts
            .then(|| {
                words
                    .iter()
                    .filter_map(|(word, prefix)| {
                        let end = at + word.len();
                        let slice = bytes.get(at..end)?;
                        if !slice
                            .iter()
                            .zip(word)
                            .all(|(&b, &w)| b.to_ascii_lowercase() == w as u8)
                        {
                            return None;
                        }
                        let mut end = end;
                        if *prefix {
                            while bytes.get(end).is_some_and(|&b| word_byte(b)) {
                                end += 1;
                            }
                        } else if bytes.get(end).is_some_and(|&b| word_byte(b)) {
                            return None;
                        }
                        Some(end)
                    })
                    .max()
            })
            .flatten();
        match longest {
            Some(end) => {
                found.push(at..end);
                at = end;
            }
            None => at += 1,
        }
    }
    found
}

/// Mattermost's emoticons and the emoji each one shows as, longest first
/// where one starts another. Letters match in either case.
const EMOTICONS: &[(&str, &str)] = &[
    (":-)", "slightly_smiling_face"),
    (":)", "slightly_smiling_face"),
    (";-)", "wink"),
    (";)", "wink"),
    (":-o", "scream"),
    (":o", "open_mouth"),
    (":-]", "smirk"),
    (":]", "smirk"),
    (":-d", "smile"),
    (":d", "smile"),
    ("x-d", "stuck_out_tongue_closed_eyes"),
    (":-p", "stuck_out_tongue"),
    (":p", "stuck_out_tongue"),
    (":-[", "rage"),
    (":[", "rage"),
    (":-@", "rage"),
    (":@", "rage"),
    (":`-(", "cry"),
    (":'-(", "cry"),
    (":\u{2019}-(", "cry"),
    (":`(", "cry"),
    (":'(", "cry"),
    (":\u{2019}(", "cry"),
    (":-(", "slightly_frowning_face"),
    (":(", "slightly_frowning_face"),
    (":-/", "confused"),
    (":/", "confused"),
    (":-s", "confounded"),
    (":s", "confounded"),
    (":-|", "neutral_face"),
    (":|", "neutral_face"),
    (":-$", "flushed"),
    (":$", "flushed"),
    (":-x", "mask"),
    ("</3", "broken_heart"),
    ("<3", "heart"),
];

/// `text` with its emoticons, such as `:)` and `<3`, written as the
/// `:name:` codes of the emoji Mattermost shows for them. As there, one
/// counts only between non-word characters, and code, links and URLs are
/// left alone.
pub fn emoticons_as_emoji_codes(text: &str) -> String {
    if !text
        .as_bytes()
        .iter()
        .any(|&b| matches!(b, b':' | b';' | b'x' | b'X' | b'<'))
    {
        return text.to_owned();
    }
    let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for run in text_runs(text) {
        let run_text = &text[run.clone()];
        let urls = link_spans(run_text);
        let mut at = 0;
        while at < run_text.len() {
            let rest = &run_text[at..];
            let after_word = run_text[..at].chars().next_back().is_some_and(word);
            let found = (!after_word)
                .then(|| {
                    EMOTICONS.iter().find(|(emoticon, _)| {
                        rest.get(..emoticon.len())
                            .is_some_and(|head| head.eq_ignore_ascii_case(emoticon))
                            && !rest[emoticon.len()..].chars().next().is_some_and(word)
                    })
                })
                .flatten()
                .filter(|(emoticon, _)| {
                    let end = at + emoticon.len();
                    !urls.iter().any(|url| at < url.end && url.start < end)
                });
            match found {
                Some((emoticon, name)) => {
                    let start = run.start + at;
                    out.push_str(&text[copied..start]);
                    out.push(':');
                    out.push_str(name);
                    out.push(':');
                    at += emoticon.len();
                    copied = run.start + at;
                }
                None => at += rest.chars().next().map_or(1, char::len_utf8),
            }
        }
    }
    out.push_str(&text[copied..]);
    out
}

/// The source ranges of plain text outside code, links and images, where
/// the source reads exactly as the text (no escapes or character
/// references), joining adjacent text events.
fn text_runs(text: &str) -> Vec<Range<usize>> {
    let mut runs = Vec::new();
    let mut current: Option<(Range<usize>, String)> = None;
    let mut inside = 0usize;
    let finish = |run: Option<(Range<usize>, String)>, runs: &mut Vec<Range<usize>>| {
        if let Some((range, decoded)) = run
            && text[range.clone()] == decoded
        {
            runs.push(range);
        }
    };
    for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
        match event {
            Event::Text(decoded) if inside == 0 => match &mut current {
                Some((run, joined)) if run.end == range.start => {
                    run.end = range.end;
                    joined.push_str(&decoded);
                }
                _ => {
                    finish(current.take(), &mut runs);
                    current = Some((range, decoded.into_string()));
                }
            },
            other => {
                finish(current.take(), &mut runs);
                match other {
                    Event::Start(Tag::Link { .. } | Tag::Image { .. } | Tag::CodeBlock(_)) => {
                        inside += 1;
                    }
                    Event::End(TagEnd::Link | TagEnd::Image | TagEnd::CodeBlock) => {
                        inside = inside.saturating_sub(1);
                    }
                    _ => {}
                }
            }
        }
    }
    finish(current.take(), &mut runs);
    runs
}

#[cfg(test)]
mod wide_tests {
    use super::wide_blocks;

    #[test]
    fn tables_and_code_blocks_come_out_as_written() {
        let text = "Numbers:\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\nthen\n\n```rust\nfn main() {}\n```\n\n`inline` stays";
        assert_eq!(
            wide_blocks(text),
            [
                "| a | b |\n|---|---|\n| 1 | 2 |",
                "```rust\nfn main() {}\n```"
            ]
        );
        assert!(wide_blocks("just `code` and words").is_empty());
    }
}

#[cfg(test)]
mod key_tests {
    use super::link_keys_in_source;

    #[test]
    fn issue_keys_link_outside_code_and_links() {
        let rules = [("PROJ-", "https://tracker.example.com/browse/PROJ-{id}")];
        assert_eq!(
            link_keys_in_source("Fixed PROJ-12 and PROJ-7.", &rules),
            "Fixed [PROJ-12](https://tracker.example.com/browse/PROJ-12) and \
             [PROJ-7](https://tracker.example.com/browse/PROJ-7)."
        );
        assert_eq!(link_keys_in_source("`PROJ-12`", &rules), "`PROJ-12`");
        assert_eq!(
            link_keys_in_source("XPROJ-12 PROJ-12a PROJ-", &rules),
            "XPROJ-12 PROJ-12a PROJ-"
        );
        assert_eq!(
            link_keys_in_source(
                "[see](https://x.example/PROJ-12) https://y.example/PROJ-3",
                &rules
            ),
            "[see](https://x.example/PROJ-12) https://y.example/PROJ-3"
        );
        assert_eq!(
            link_keys_in_source("ticket 42", &[("ticket ", "https://t.example/{key}")]),
            "[ticket 42](https://t.example/ticket 42)"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_blocks_come_without_their_fences() {
        let text = "See:\n```Rust title\nfn main() {}\n```\n- item\n\n  ~~~\n  a\n  ~~~\n";
        assert_eq!(
            code_blocks(text),
            [
                (Some("rust".to_string()), "fn main() {}\n".to_string()),
                (None, "a\n".to_string()),
            ]
        );
    }

    #[test]
    fn marked_words_are_whole_words_outside_code_and_links() {
        let words = |list: &[&str]| list.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>();
        assert_eq!(
            mark_words_in_source("Deploy the deployer, deploy!", &words(&["deploy"])),
            "[Deploy](mark:) the deployer, [deploy](mark:)!"
        );
        assert_eq!(
            mark_words_in_source("deploying and deploys", &words(&["deploy*"])),
            "[deploying](mark:) and [deploys](mark:)"
        );
        assert_eq!(
            mark_words_in_source(
                "the staging server is down",
                &words(&["staging server", "staging"])
            ),
            "the [staging server](mark:) is down"
        );
        for text in [
            "`deploy` and\n```\ndeploy\n```",
            "[deploy](https://example.com)",
            "https://example.com/deploy",
            "[@deploy](matty://user/deploy)",
        ] {
            assert_eq!(mark_words_in_source(text, &words(&["deploy"])), text);
        }
        assert_eq!(
            mark_words_in_source("**Größe** and größer", &words(&["GRÖSSE", "größe"])),
            "**[Größe](mark:)** and größer"
        );
        assert_eq!(mark_words_in_source("a_b", &words(&["_"])), "a_b");
        assert_eq!(
            mark_words_in_source("snake_case", &words(&["snake_case"])),
            "[snake\\_case](mark:)"
        );
    }

    #[test]
    fn emoticons_become_emoji_codes_between_words_only() {
        assert_eq!(
            emoticons_as_emoji_codes("hi :) ok :-D ;) <3 </3 :'( X-D :P"),
            "hi :slightly_smiling_face: ok :smile: :wink: :heart: :broken_heart: :cry: \
             :stuck_out_tongue_closed_eyes: :stuck_out_tongue:"
        );
        assert_eq!(
            emoticons_as_emoji_codes("(nice :))"),
            "(nice :slightly_smiling_face:)"
        );
        for text in [
            "a:) :pizza: :ok_hand: :Dx",
            "C:/path and https://example.com/a:)b",
            "`:)` and\n```\n:(\n```",
            "[:)](https://example.com)",
        ] {
            assert_eq!(emoticons_as_emoji_codes(text), text);
        }
    }

    fn rewrite(text: &str) -> String {
        link_entities_in_source(text, &|name| name == "tada")
    }

    #[test]
    fn channel_links_show_display_names() {
        let names = |name: &str| (name == "town-square").then(|| "Town Square [HQ]".to_owned());
        assert_eq!(
            resolve_channel_links(
                &rewrite("see ~Town-Square, and [here](matty://channel/town-square)"),
                &names
            ),
            "see [~Town Square \\[HQ\\]](matty://channel/town-square), \
             and [here](matty://channel/town-square)"
        );
    }

    /// As in Mattermost, `~name` links only when it names a channel the
    /// client knows; anything else stays the text it was written as.
    #[test]
    fn an_unknown_channel_mention_stays_text() {
        let names = |name: &str| {
            ["town-square", "off_topic", "release-2026-11"]
                .contains(&name)
                .then(|| name.to_uppercase())
        };
        let resolved = |text: &str| resolve_channel_links(&rewrite(text), &names);
        for (text, shown) in [
            ("it took ~12 years", "it took \\~12 years"),
            (
                "~nope, but ~town-square.",
                "\\~nope, but [~TOWN-SQUARE](matty://channel/town-square).",
            ),
            // Names with underscores and hyphens, punctuation after them.
            ("~off_topic!", "[~OFF\\_TOPIC](matty://channel/off_topic)!"),
            (
                "(~release-2026-11)",
                "([~RELEASE-2026-11](matty://channel/release-2026-11))",
            ),
            (
                "~release-2026-11-",
                "[~RELEASE-2026-11](matty://channel/release-2026-11)-",
            ),
            // An unknown name with an underscore keeps its escape.
            ("~not_here", "\\~not\\_here"),
            // A tilde alone, strikethrough, and an approximate range.
            ("~ alone", "~ alone"),
            ("~~struck~~", "~~struck~~"),
            ("~12 to ~15 years", "\\~12 to \\~15 years"),
            // Direct and group message names are known only when told.
            ("~abc__def", "\\~abc\\_\\_def"),
        ] {
            assert_eq!(resolved(text), shown, "{text}");
        }
    }

    #[test]
    fn entities_become_links() {
        assert_eq!(
            rewrite("hi @ana, see ~town-square and #release :tada:"),
            "hi [@ana](matty://user/ana), see [~town-square](matty://channel/town-square) \
             and [#release](matty://hashtag/release) ![:tada:](emoji:tada)"
        );
    }

    #[test]
    fn system_emoji_become_named_glyphs() {
        let glyph = |name: &str| match name {
            "clown_face" => Some("🤡".to_owned()),
            "+1_medium_skin_tone" => Some("👍🏽".to_owned()),
            _ => None,
        };
        let glyph_name = |glyph: &str| match glyph {
            "🤡" => Some("clown_face".to_owned()),
            "👍" => Some("+1".to_owned()),
            "©" => Some("copyright".to_owned()),
            "👍🏽" => Some("+1_medium_skin_tone".to_owned()),
            _ => None,
        };
        let known = |name: &str| glyph(name).is_some() || name == "tada";
        assert_eq!(
            link_entities_and_emoji_in_source(
                "lol :clown_face: :+1_medium_skin_tone: :tada: :nope: `:clown_face:`",
                &known,
                &glyph,
                &glyph_name,
            ),
            "lol ![🤡](emoji:clown_face) ![👍🏽](emoji:+1_medium_skin_tone) \
             ![:tada:](emoji:tada) :nope: `:clown_face:`"
        );
        // Typed as glyphs: the longest one known, never inside code, and
        // other scripts' letters stay as they are.
        assert_eq!(
            link_entities_and_emoji_in_source("ок 👍🏽👍 — `🤡` 🤡 ©", &known, &glyph, &glyph_name,),
            "ок ![👍🏽](emoji:+1_medium_skin_tone)![👍](emoji:+1) — `🤡` ![🤡](emoji:clown_face) ©"
        );
    }

    #[test]
    fn specials_and_markup_around_entities() {
        assert_eq!(
            rewrite("**@here** _~dev_"),
            "**[@here](matty://special/here)** _[~dev](matty://channel/dev)_"
        );
    }

    #[test]
    fn code_links_and_urls_are_left_alone() {
        for text in [
            "`@ana`",
            "```\n@ana ~dev\n```",
            "[@ana](https://example.com)",
            "see https://example.com/~dev/#section ok",
            "mail ana@example.com",
        ] {
            assert_eq!(rewrite(text), text);
        }
    }

    #[test]
    fn labels_are_escaped() {
        assert_eq!(
            rewrite("@first_last"),
            r"[@first\_last](matty://user/first_last)"
        );
    }

    /// A name with Markdown's special characters in it, escaped, reads as
    /// itself, and in `**…**` is one bold run of it.
    #[test]
    fn escaped_inline_text_reads_as_written() {
        for name in [
            "Ada *the* Countess",
            "snake_case_name",
            "a`b`",
            "[x](https://example.com)",
            "back\\slash",
            "~~gone~~",
            "$x^2$",
            "<b>bold</b>",
            "Tom &amp; Jerry",
            "**",
        ] {
            let escaped = escape_inline(name);
            let doc = crate::parse(&format!("**{escaped}**"));
            assert!(
                matches!(
                    doc.blocks.as_slice(),
                    [crate::Block::Paragraph(inlines)]
                        if matches!(inlines.as_slice(), [crate::Inline::Strong(_)])
                ),
                "{name:?} is one bold run: {doc:?}"
            );
            assert_eq!(crate::to_plain(&doc).trim(), name, "{name:?}");
        }
    }

    #[test]
    fn escaped_text_is_kept() {
        assert_eq!(rewrite(r"\@ana \#tag"), r"\@ana \#tag");
    }

    #[test]
    fn tables_and_lists() {
        assert_eq!(
            rewrite("- @ana\n\n| a |\n| - |\n| ~dev |"),
            "- [@ana](matty://user/ana)\n\n| a |\n| - |\n| [~dev](matty://channel/dev) |"
        );
    }

    #[test]
    fn rewrite_source_matches_individual_passes() {
        let glyph = |name: &str| match name {
            "clown_face" => Some("🤡".to_owned()),
            "slightly_smiling_face" => Some("🙂".to_owned()),
            _ => None,
        };
        let glyph_name = |g: &str| match g {
            "🤡" => Some("clown_face".to_owned()),
            _ => None,
        };
        let is_emoji = |name: &str| glyph(name).is_some() || name == "tada";
        let rules = [("PROJ-", "https://tracker.example/PROJ-{id}")];
        let old_chain = |text: &str, emoticons: bool, rules: &[(&str, &str)]| {
            let body = crate::flavor::close_fences_with_trailing_text(text);
            let (body, _) = crate::flavor::image_dimensions(&body);
            let body = if emoticons {
                emoticons_as_emoji_codes(&body)
            } else {
                body
            };
            let body = crate::flavor::mattermost_strong(&body);
            let linked = link_entities_and_emoji_in_source(&body, &is_emoji, &glyph, &glyph_name);
            let linked = if rules.is_empty() {
                linked
            } else {
                link_keys_in_source(&linked, rules)
            };
            crate::flavor::hard_line_breaks(&linked)
        };
        for text in [
            "plain text without triggers",
            "hi @ana, see ~town-square #release :tada: :clown_face: 🤡 :)\nnext line",
            "Fixed PROJ-12 and https://x.example/PROJ-99 and `PROJ-3` and @PROJ-1",
            "Steps:\n3. First PROJ-4 @ana\n4. Second :tada:",
            "> Quote @ana\n> 3. Item PROJ-7\n> more",
            "** spaced bold ** and ![alt](https://x.test/a.png =100x50)\nnext",
            "```\ncode @ana PROJ-8\n``` #783\nafter",
            r"\@ana PROJ-5 :)",
            "![two\nlines](x.png) and PROJ-6",
        ] {
            for emoticons in [false, true] {
                for key_rules in [&[][..], &rules[..]] {
                    assert_eq!(
                        rewrite_source(text, emoticons, &is_emoji, &glyph, &glyph_name, key_rules),
                        old_chain(text, emoticons, key_rules),
                        "mismatch for {text:?} emoticons={emoticons} rules={key_rules:?}"
                    );
                }
            }
        }
    }
}
