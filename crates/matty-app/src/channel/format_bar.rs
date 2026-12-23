//! The formatting bar's Markdown (#219): bold, italic, strikethrough,
//! headings, links, code, quotes, lists, tables and dates, as the
//! composer's buttons and shortcuts write them. Every button runs the same
//! code as its shortcut, so a second press takes the format off again.
//! Preview (Cmd/Ctrl+Alt+P) shows the message as it will post.

use std::ops::Range;
use std::rc::Rc;

use gpui_icons::LucideIcon;
use gpui_kit::base::h_flex;
use gpui_kit::{
    App, AppContext as _, Context, Entity, InteractiveElement, IntoElement, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};

use super::composer_box::{Section, Tool};
use super::{ChannelCommand, unwrap_selection};
use crate::menu_commands;
use crate::style::{self, ghost_icon, metrics, scaled};
use crate::t;
use crate::ui::button::{Button, ButtonSize, ButtonVariant, style_button};
use crate::ui::composer::ComposerState;
use crate::ui::menu::{Menu, MenuItem, MenuState};
use crate::ui::theme::UiTheme;

/// Puts `text` over `range` of the composer and selects `after`.
pub(super) fn put(
    composer: &mut ComposerState,
    range: Range<usize>,
    text: impl Into<SharedString>,
    after: Range<usize>,
    window: &mut Window,
    cx: &mut Context<ComposerState>,
) {
    let text = text.into();
    composer.input().update(cx, |input, cx| {
        input.set_selected_range(range, cx);
        input.replace(text, window, cx);
        input.set_selected_range(after, cx);
    });
}

/// Puts `text` over the composer's selection.
fn insert(
    composer: &Entity<ComposerState>,
    text: impl Into<SharedString>,
    window: &mut Window,
    cx: &mut App,
) {
    let input = composer.read(cx).input().clone();
    let text = text.into();
    input.update(cx, |input, cx| input.replace(text, window, cx));
}

/// The composer's text and selection.
fn draft(composer: &Entity<ComposerState>, cx: &App) -> (String, Range<usize>) {
    let composer = composer.read(cx);
    (composer.value(cx).to_string(), composer.selection(cx))
}

fn clipboard_text(cx: &App) -> Option<String> {
    cx.read_from_clipboard()?.text()
}

/// Whether `text` is one web address.
fn is_url(text: &str) -> bool {
    (text.starts_with("https://") || text.starts_with("http://"))
        && !text.contains(char::is_whitespace)
}

/// The line break needed for text put at `at` in `value` to start on a
/// line of its own.
fn line_break_before(value: &str, at: usize) -> &'static str {
    match value.get(..at) {
        Some(before) if !before.is_empty() && !before.ends_with('\n') => "\n",
        _ => "",
    }
}

/// The lines of `value`, each with where it starts.
fn placed_lines(value: &str) -> Vec<(usize, &str)> {
    let mut start = 0;
    value
        .split('\n')
        .map(|line| {
            let row = (start, line);
            start += line.len() + 1;
            row
        })
        .collect()
}

/// The run of `lines` around the one at `here` that are all `inside`.
fn run_around(lines: &[(usize, &str)], here: usize, inside: impl Fn(&str) -> bool) -> Range<usize> {
    let first = lines[..here]
        .iter()
        .rposition(|(_, line)| !inside(line))
        .map_or(0, |index| index + 1);
    let end = lines[here..]
        .iter()
        .position(|(_, line)| !inside(line))
        .map_or(lines.len(), |index| here + index);
    first..end
}

/// The part of the text that `lines` ([`placed_lines`]) take up.
fn span_of(lines: &[(usize, &str)]) -> Range<usize> {
    match (lines.first(), lines.last()) {
        (Some((start, _)), Some((last, line))) => *start..last + line.len(),
        _ => 0..0,
    }
}

/// Wraps the composer's selection in `before` and `after`, or takes them
/// off when it is already wrapped (#115). The format shortcuts and the
/// toolbar buttons share it.
pub(crate) fn toggle_format(
    composer: &mut ComposerState,
    before: &str,
    after: &str,
    window: &mut Window,
    cx: &mut Context<ComposerState>,
) {
    let value = composer.value(cx);
    if let Some((wrapped, selection)) =
        unwrap_selection(&value, composer.selection(cx), before, after)
    {
        let inside = value[wrapped.start + before.len()..wrapped.end - after.len()].to_string();
        put(composer, wrapped, inside, selection, window, cx);
        return;
    }
    if before == FENCE_OPEN {
        let (before, after) = fence_for(&value, composer.selection(cx));
        composer.wrap_selection(&before, &after, window, cx);
        return;
    }
    composer.wrap_selection(before, after, window, cx);
    if after == "](url)" {
        // The link's `url` is selected, ready to paste over.
        let end = composer.selection(cx).end;
        composer.set_selection(end + 2..end + 5, cx);
    }
}

/// A code block's fences, as the code block shortcut and button wrap the
/// selection in.
pub(crate) const FENCE_OPEN: &str = "```\n";
pub(crate) const FENCE_CLOSE: &str = "\n```";

/// The fences for `selection` in `value`, each on a line of its own: a
/// selection that starts or ends partway through a line gets a newline
/// to break it there.
fn fence_for(value: &str, selection: Range<usize>) -> (String, String) {
    let selected = &value[selection.clone()];
    // A fence inside the selection would close the block early; a longer
    // one outside holds it.
    let inner = selected
        .lines()
        .map(|line| {
            let line = line.trim_start();
            line.len() - line.trim_start_matches('`').len()
        })
        .filter(|run| *run >= 3)
        .max();
    let fence = "`".repeat(inner.map_or(3, |run| run + 1));
    let mut before = format!("{fence}\n");
    if selection.start > 0 && !value[..selection.start].ends_with('\n') {
        before.insert(0, '\n');
    }
    let mut after = if selected.ends_with('\n') {
        fence
    } else {
        format!("\n{fence}")
    };
    if selection.end < value.len() && !value[selection.end..].starts_with('\n') {
        after.push('\n');
    }
    (before, after)
}

/// A two-column table to insert at `at` in `value`, on lines of its own:
/// the text and, within it, the first header cell to select so it can be
/// typed over.
fn table_at(value: &str, at: usize, column: &str) -> (String, Range<usize>) {
    // An empty line before and after, so no Markdown reader takes the
    // table for the paragraph's next line.
    let mut text = String::new();
    if at > 0 && !value[..at].ends_with("\n\n") {
        text.push_str(if value[..at].ends_with('\n') {
            "\n"
        } else {
            "\n\n"
        });
    }
    let first = text.len() + 2;
    text.push_str(&format!("| {column} | {column} |\n| --- | --- |\n|  |  |"));
    if at < value.len() && !value[at..].starts_with("\n\n") {
        text.push_str(if value[at..].starts_with('\n') {
            "\n"
        } else {
            "\n\n"
        });
    }
    (text, first..first + column.len())
}

/// Puts a table skeleton at the composer's caret, its first header cell
/// selected. With the caret in a table already, tidies that table instead
/// (see [`tidy_table`]).
pub(crate) fn insert_table(
    composer: &mut ComposerState,
    window: &mut Window,
    cx: &mut Context<ComposerState>,
) {
    let value = composer.value(cx);
    let at = composer.selection(cx).end;
    if let Some((range, text, caret)) = tidy_table(&value, at) {
        if value[range.clone()] != text {
            put(composer, range, text, caret..caret, window, cx);
        }
        return;
    }
    let (text, cell) = table_at(&value, at, &t!("format-table-column"));
    let cell = at + cell.start..at + cell.end;
    put(composer, at..at, text, cell, window, cx);
}

/// What pasting `pasted` over `selected` makes, as the web app does: a
/// web address pasted over text that is not one links the text,
/// `[text](address)`. `None` pastes as usual.
pub(crate) fn paste_link(selected: &str, pasted: &str) -> Option<String> {
    let url = pasted.trim();
    // Spaces at the selection's edges stay outside the link.
    let text = selected.trim();
    if !is_url(url) || is_url(text) || text.is_empty() || selected.contains('\n') {
        return None;
    }
    let start = selected.len() - selected.trim_start().len();
    let end = start + text.len();
    Some(format!(
        "{}[{text}]({url}){}",
        &selected[..start],
        &selected[end..]
    ))
}

/// Query keys that only track where a link was clicked (#1505): dropped
/// from a pasted address, as Firefox's "Copy clean link" does.
const TRACKING_KEYS: &[&str] = &[
    "fbclid",
    "gclid",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "yclid",
    "mc_eid",
    "mc_cid",
    "igshid",
    "_hsenc",
    "_hsmi",
    "mkt_tok",
    "oly_enc_id",
    "oly_anon_id",
    "vero_id",
    "rb_clickid",
];

/// `pasted` without its tracking parameters (#1505), when it is one web
/// address that has some: `utm_*` and [`TRACKING_KEYS`]. Everything else,
/// the order of what stays and the fragment, is kept as it was.
pub(crate) fn clean_link(pasted: &str) -> Option<String> {
    let url = pasted.trim();
    if !is_url(url) {
        return None;
    }
    let (rest, fragment) = match url.split_once('#') {
        Some((rest, fragment)) => (rest, Some(fragment)),
        None => (url, None),
    };
    let (base, query) = rest.split_once('?')?;
    let tracking = |pair: &&str| {
        let key = pair.split('=').next().unwrap_or_default();
        let key = key.to_ascii_lowercase();
        key.starts_with("utm_") || TRACKING_KEYS.contains(&key.as_str())
    };
    let pairs: Vec<&str> = query.split('&').collect();
    let kept: Vec<&str> = pairs
        .iter()
        .filter(|pair| !tracking(pair))
        .copied()
        .collect();
    if kept.len() == pairs.len() {
        return None;
    }
    let mut clean = base.to_string();
    if !kept.is_empty() {
        clean.push('?');
        clean.push_str(&kept.join("&"));
    }
    if let Some(fragment) = fragment {
        clean.push('#');
        clean.push_str(fragment);
    }
    Some(clean)
}

/// Whether pasted links lose their tracking parameters: the setting.
pub(crate) fn cleans_links(cx: &App) -> bool {
    crate::settings::get(cx).clean_links
}

/// Pastes text the way the message box prefers it: a link over selected
/// text, copied cells as a table, code in a fence, an address without its
/// tracking. `false` leaves it to go in as it is.
pub(crate) fn paste_text(
    composer: &Entity<ComposerState>,
    item: &gpui_kit::ClipboardItem,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    paste_link_over_selection(composer, item, window, cx)
        || paste_table(composer, item, window, cx)
        || paste_code(composer, item, window, cx)
        || paste_clean_link(composer, item, window, cx)
}

/// Text dropped on `composer` goes in as a paste would, where it was dropped.
pub(crate) fn drop_as_paste(composer: &Entity<ComposerState>, cx: &mut App) {
    let input = composer.read(cx).input().clone();
    let composer = composer.downgrade();
    input.update(cx, |input, _| {
        input.set_drop_handler(move |item, window, cx| {
            composer
                .upgrade()
                .is_some_and(|composer| paste_text(&composer, item, window, cx))
        })
    });
}

/// Puts text dropped beside `composer`, on the conversation it writes in, at
/// its caret.
pub(crate) fn drop_at_caret(
    composer: &Entity<ComposerState>,
    text: &gpui_kit::DraggedText,
    window: &mut Window,
    cx: &mut App,
) {
    composer.update(cx, |composer, cx| {
        // What is selected stays: the drop wasn't aimed at it.
        let caret = composer.input().read(cx).cursor();
        composer.set_selection(caret..caret, cx);
        composer.focus(window, cx);
    });
    let item = gpui_kit::ClipboardItem::new_string(text.text().to_string());
    if !paste_text(composer, &item, window, cx) {
        insert(composer, text.text().replace("\r\n", "\n"), window, cx);
    }
}

/// Pastes a web address without its tracking parameters (see
/// [`clean_link`]), except inside code; `false` leaves the paste to the
/// composer.
pub(crate) fn paste_clean_link(
    composer: &Entity<ComposerState>,
    item: &gpui_kit::ClipboardItem,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if !cleans_links(cx) {
        return false;
    }
    let Some(clean) = item.text().as_deref().and_then(clean_link) else {
        return false;
    };
    let (value, selection) = draft(composer, cx);
    if in_code(&value, selection.start) {
        return false;
    }
    insert(composer, clean, window, cx);
    true
}

/// Pastes a web address over the composer's selected text as a link to it
/// (see [`paste_link`]); `false` leaves the paste to the composer.
pub(crate) fn paste_link_over_selection(
    composer: &Entity<ComposerState>,
    item: &gpui_kit::ClipboardItem,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let Some(mut pasted) = item.text() else {
        return false;
    };
    if cleans_links(cx)
        && let Some(clean) = clean_link(&pasted)
    {
        pasted = clean;
    }
    let (value, selection) = draft(composer, cx);
    // Nothing selected is no text to link.
    let link = value
        .get(selection)
        .and_then(|selected| paste_link(selected, &pasted));
    let Some(link) = link else {
        return false;
    };
    insert(composer, link, window, cx);
    true
}

/// Cells copied from a spreadsheet (rows of tab-separated cells, at least
/// two rows of at least two cells, every row as wide) as a Markdown
/// table, the first row its header. Anything else, such as tab-indented
/// code or a log, is `None` and pastes as it is.
pub(crate) fn pasted_table(pasted: &str) -> Option<String> {
    let rows: Vec<Vec<&str>> = pasted
        .trim_end_matches(['\n', '\r'])
        .lines()
        .map(|line| line.trim_end_matches('\r').split('\t').collect())
        .collect();
    let columns = rows.first()?.len();
    let shaped = rows.len() >= 2
        && columns >= 2
        && rows.iter().all(|row| row.len() == columns)
        // A row starting with a tab is indentation, not an empty cell.
        && rows.iter().all(|row| !row[0].is_empty() || row.iter().all(|cell| cell.is_empty()))
        && rows.iter().any(|row| row.iter().any(|cell| !cell.trim().is_empty()));
    if !shaped {
        return None;
    }
    let line = |row: &[&str]| {
        let cells: Vec<String> = row
            .iter()
            .map(|cell| cell.trim().replace('|', "\\|"))
            .collect();
        format!("| {} |", cells.join(" | "))
    };
    let mut table = vec![line(&rows[0]), format!("|{}", " --- |".repeat(columns))];
    table.extend(rows[1..].iter().map(|row| line(row)));
    Some(table.join("\n"))
}

/// Pastes spreadsheet cells as a Markdown table (see [`pasted_table`]),
/// on lines of their own; `false` leaves the paste to the composer.
pub(crate) fn paste_table(
    composer: &Entity<ComposerState>,
    item: &gpui_kit::ClipboardItem,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let Some(table) = item.text().as_deref().and_then(pasted_table) else {
        return false;
    };
    let (value, selection) = draft(composer, cx);
    if in_code(&value, selection.start) {
        return false;
    }
    // A table needs a line of its own above and below.
    let above = line_break_before(&value, selection.start);
    insert(composer, format!("{above}{table}\n"), window, cx);
    true
}

/// Pasted text that reads as code (#1544) in a fenced block, or `None`
/// for prose, lists, logs and anything already fenced. Code here is at
/// least three lines, most of them shaped like code (brackets, `;`,
/// operators or a leading keyword), with indentation or brackets
/// somewhere, and no sentence of prose.
pub(crate) fn pasted_code(pasted: &str) -> Option<String> {
    let text = pasted.replace("\r\n", "\n");
    let text = text.trim_matches('\n').trim_end();
    if text.contains("```") {
        return None;
    }
    let lines: Vec<&str> = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect();
    if lines.len() < 3 {
        return None;
    }
    let markdown = |line: &str| {
        let line = line.trim_start();
        ["- ", "* ", "+ ", "> ", "# ", "## ", "### "]
            .iter()
            .any(|marker| line.starts_with(marker))
            || line.split_once(". ").is_some_and(|(number, _)| {
                !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit())
            })
    };
    // A sentence, or a run of plain words such as "for now I'll wait".
    let prose = |line: &str| {
        let line = line.trim();
        let words = line.split_whitespace().count();
        (line.ends_with(['.', '?', '!']) && words >= 6 && !line.starts_with(['/', '#', '*', '-']))
            || (words >= 5
                && line
                    .chars()
                    .all(|c| c.is_alphabetic() || matches!(c, ' ' | '\'' | '’' | ',')))
    };
    if lines.iter().any(|line| markdown(line) || prose(line)) {
        return None;
    }
    let shaped = lines.iter().filter(|line| code_line(line)).count();
    let indented = lines
        .iter()
        .any(|line| line.starts_with("  ") || line.starts_with('\t'));
    let brackets = text.contains(['{', '}', '(', ')', '[', ']']);
    (shaped * 5 >= lines.len() * 3 && (indented || brackets)).then(|| format!("```\n{text}\n```"))
}

/// Whether one line looks like code: a comment, a call, a closing
/// bracket or `;`, an operator prose does not use, a `key: value` line,
/// or a leading keyword with a call, indentation or a code ending. A
/// keyword alone is not enough, since "if", "for" and "let" open
/// sentences too.
fn code_line(line: &str) -> bool {
    const KEYWORDS: [&str; 34] = [
        "fn", "pub", "let", "const", "var", "def", "class", "import", "from", "return", "if",
        "else", "elif", "for", "while", "struct", "enum", "impl", "use", "function", "async",
        "await", "package", "func", "#include", "public", "private", "static", "SELECT", "echo",
        "export", "try", "catch", "match",
    ];
    let indented = line.starts_with([' ', '\t']);
    let line = line.trim();
    let call = line
        .char_indices()
        .any(|(at, c)| c == '(' && line[..at].ends_with(|p: char| p.is_alphanumeric() || p == '_'));
    let operator = ["=>", "->", "::", "==", "!=", "&&", "||", " = ", "</", "/>"]
        .iter()
        .any(|operator| line.contains(operator));
    let shaped = line.starts_with("//")
        || line.starts_with("/*")
        || line.ends_with([';', '{', '}', '(', '[', ']'])
        || (line.ends_with(')') && call)
        || operator;
    let key_value = line.split_once(':').is_some_and(|(key, value)| {
        !key.is_empty()
            && key
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '"'))
            && (value.is_empty() || value.starts_with(' '))
    });
    let keyword = KEYWORDS.iter().any(|keyword| {
        line.strip_prefix(keyword)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '(', '{', ':', '<']))
    });
    shaped || key_value || (keyword && (call || indented || line.ends_with([':', '{', ';'])))
}

/// Whether pasted code becomes a code block: the setting.
fn fences_code(cx: &App) -> bool {
    crate::settings::get(cx).paste_code_blocks
}

/// Pastes code as a fenced block on lines of its own (see
/// [`pasted_code`]), except inside code. The text goes in first and the
/// fence second, as two edits, so one undo leaves the paste as it was
/// copied. `false` leaves the paste to the composer.
pub(crate) fn paste_code(
    composer: &Entity<ComposerState>,
    item: &gpui_kit::ClipboardItem,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if !fences_code(cx) {
        return false;
    }
    let pasted = item.text().unwrap_or_default();
    let Some(block) = pasted_code(&pasted) else {
        return false;
    };
    let (value, selection) = draft(composer, cx);
    if in_code(&value, selection.start) {
        return false;
    }
    // A fence needs a line of its own above and below.
    let above = line_break_before(&value, selection.start);
    insert(composer, pasted.replace("\r\n", "\n"), window, cx);
    // Where the paste ended, as the input has it.
    let end = composer.read(cx).selection(cx).end;
    let pasted = selection.start..end;
    replace_range(composer, pasted, format!("{above}{block}\n"), window, cx);
    true
}

/// Pastes the clipboard's text as it was copied (#1548), skipping what a
/// paste otherwise makes of it: a link over the selection, a table, a code
/// block, a cleaned link.
pub(crate) fn paste_plain(composer: &Entity<ComposerState>, window: &mut Window, cx: &mut App) {
    if let Some(text) = clipboard_text(cx) {
        insert(composer, text.replace("\r\n", "\n"), window, cx);
    }
}

/// Puts `text` over `range` of the draft as one edit, so one undo takes
/// it back: "Use page title" on the link preview (#1630).
pub(crate) fn replace_range(
    composer: &Entity<ComposerState>,
    range: Range<usize>,
    text: String,
    window: &mut Window,
    cx: &mut App,
) {
    composer.update(cx, |composer, cx| {
        if composer.value(cx).get(range.clone()).is_none() {
            return;
        }
        composer.input().update(cx, |input, cx| {
            input.set_selected_range(range, cx);
            input.replace(text, window, cx);
        });
    });
}

/// Ctrl/Cmd+Alt+Shift+V: the clipboard as a quote, on lines of its own.
pub(crate) fn paste_quote(composer: &Entity<ComposerState>, window: &mut Window, cx: &mut App) {
    if let Some(text) = clipboard_text(cx) {
        let (value, selection) = draft(composer, cx);
        insert(composer, quoted_paste(&value, selection, &text), window, cx);
    }
}

/// The clipboard as a Markdown list (#1726), one item per line, on
/// lines of its own; nothing inside code.
pub(crate) fn paste_list(composer: &Entity<ComposerState>, window: &mut Window, cx: &mut App) {
    if let Some(text) = clipboard_text(cx) {
        let (value, selection) = draft(composer, cx);
        if let Some(list) = listed_paste(&value, selection, &text) {
            insert(composer, list, window, cx);
        }
    }
}

/// `text` as Markdown list items to put over `selection` in `value`:
/// numbered when the caret's line is a numbered item, else bullets.
/// Marks the lines already had are dropped, so they aren't doubled, and
/// blank lines are skipped. `None` inside code or with nothing to list.
pub(crate) fn listed_paste(value: &str, selection: Range<usize>, text: &str) -> Option<String> {
    if in_code(value, selection.start) {
        return None;
    }
    let items: Vec<&str> = text
        .lines()
        // "* 3. Step" loses both marks.
        .map(|line| strip_list_mark(strip_list_mark(line.trim())))
        .filter(|line| !line.is_empty())
        .collect();
    if items.is_empty() {
        return None;
    }
    let before = value.get(..selection.start).unwrap_or_default();
    let line = before.rsplit('\n').next().unwrap_or_default();
    let numbered = numbered_mark(line.trim_start()).is_some();
    let list: Vec<String> = items
        .iter()
        .enumerate()
        .map(|(at, item)| match numbered {
            true => format!("{}. {item}", at + 1),
            false => format!("- {item}"),
        })
        .collect();
    let above = line_break_before(value, selection.start);
    Some(format!("{above}{}\n", list.join("\n")))
}

/// What a bulleted item starts with.
const BULLETS: [&str; 3] = ["- ", "* ", "+ "];

/// The length of a `12. ` or `3) ` mark at the start of `line`.
fn numbered_mark(line: &str) -> Option<usize> {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    let rest = line.get(digits..)?;
    (digits > 0 && (rest.starts_with(". ") || rest.starts_with(") "))).then_some(digits + 2)
}

/// The numbered list around `caret` counted up again (#2024): each level,
/// by indentation, from its first item's number, so a list that starts at
/// 3 still does. Returns the list's span in `value`, its new text, and the
/// caret, or `None` when the caret's line isn't a numbered item, inside
/// code, or when the numbers are already in step.
pub(crate) fn renumber_list(value: &str, caret: usize) -> Option<(Range<usize>, String, usize)> {
    if in_code(value, caret) {
        return None;
    }
    let lines = placed_lines(value);
    let here = lines.iter().rposition(|(start, _)| *start <= caret)?;
    numbered_mark(lines[here].1.trim_start())?;
    let is_item = |item: &str| {
        numbered_mark(item).is_some() || BULLETS.iter().any(|mark| item.starts_with(mark))
    };
    // Items, nested items and indented continuation lines, up to a blank line.
    let in_list = |line: &str| {
        let item = line.trim_start();
        !item.is_empty() && (is_item(item) || line.starts_with([' ', '\t']))
    };
    let list = &lines[run_around(&lines, here, in_list)];
    let span = span_of(list);
    // (indent, next number) for each open level, outermost first.
    let mut levels: Vec<(usize, u64)> = Vec::new();
    let mut text = String::new();
    let mut new_caret = caret;
    for (index, (line_start, line)) in list.iter().enumerate() {
        if index > 0 {
            text.push('\n');
        }
        let item = line.trim_start();
        let indent = line.len() - item.len();
        let is_item = is_item(item);
        if is_item {
            while levels.last().is_some_and(|(open, _)| *open > indent) {
                levels.pop();
            }
        }
        let Some(mark) = numbered_mark(item) else {
            // A bullet at a numbered level ends that numbered list there.
            if is_item && levels.last().is_some_and(|(open, _)| *open == indent) {
                levels.pop();
            }
            text.push_str(line);
            continue;
        };
        let digits = mark - 2;
        let number = match levels.last_mut() {
            Some((open, next)) if *open == indent => {
                let number = *next;
                *next += 1;
                number
            }
            _ => {
                let number = item[..digits].parse::<u64>().ok()?;
                levels.push((indent, number + 1));
                number
            }
        };
        let renumbered = format!("{}{number}{}", &line[..indent], &item[digits..]);
        if caret > line_start + indent {
            let shift = renumbered.len() as isize - line.len() as isize;
            if caret > line_start + line.len() || caret >= line_start + indent + digits {
                new_caret = new_caret.saturating_add_signed(shift);
            }
        }
        text.push_str(&renumbered);
    }
    if text == value[span.clone()] {
        return None;
    }
    Some((span, text, new_caret))
}

/// `line` without a bullet, number or checkbox it starts with.
fn strip_list_mark(line: &str) -> &str {
    let line = [
        "- [ ] ", "- [x] ", "* [ ] ", "* [x] ", "- ", "* ", "+ ", "• ", "◦ ", "▪ ",
    ]
    .iter()
    .find_map(|mark| line.strip_prefix(mark))
    .or_else(|| numbered_mark(line).and_then(|len| line.get(len..)))
    .unwrap_or(line);
    line.trim()
}

/// `text` as Markdown quote lines to put over `selection` in `value`, with
/// a line break before or after when the caret shares its line with text.
pub(crate) fn quoted_paste(value: &str, selection: Range<usize>, text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let quoted = text
        .trim_end_matches('\n')
        .split('\n')
        .map(|line| {
            if line.trim().is_empty() {
                ">".to_string()
            } else {
                format!("> {line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let after = value.get(selection.end..).unwrap_or_default();
    let above = line_break_before(value, selection.start);
    // A quote runs on into the next line, so what follows, typed or
    // already there, starts after a blank line.
    let below = if after.starts_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    format!("{above}{quoted}{below}")
}

/// Whether `at` in `value` is inside a fenced code block or an inline
/// code span, where pasted text stays as it is.
fn in_code(value: &str, at: usize) -> bool {
    let Some(before) = value.get(..at) else {
        return false;
    };
    let (lines, line) = before.rsplit_once('\n').unwrap_or(("", before));
    if matty_markdown::Fences::open_at_end(lines) {
        return true;
    }
    line.matches('`').count() % 2 == 1
}

/// A block format that starts each line: a quote or a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LineFormat {
    Quote,
    Bullets,
    Numbers,
    /// `- [ ] `, unticked.
    Tasks,
}

impl LineFormat {
    /// The marker the `index`th selected line starts with.
    fn marker(self, index: usize) -> String {
        match self {
            Self::Quote => "> ".into(),
            Self::Bullets => "- ".into(),
            Self::Numbers => format!("{}. ", index + 1),
            Self::Tasks => "- [ ] ".into(),
        }
    }

    /// The marker `line` already starts with, if it has this format's.
    fn existing(self, line: &str) -> Option<usize> {
        match self {
            Self::Quote => line.starts_with("> ").then_some(2),
            Self::Bullets => {
                (line.starts_with("- ") && Self::Tasks.existing(line).is_none()).then_some(2)
            }
            Self::Numbers => numbered_mark(line).filter(|end| line[..*end].ends_with(". ")),
            Self::Tasks => ["- [ ] ", "- [x] ", "- [X] "]
                .iter()
                .any(|task| line.starts_with(task))
                .then_some(6),
        }
    }
}

/// The length of the list marker `line` starts with when `format` would
/// replace it: a bullet (any of `-`, `*`, `+`) or number under Checklist,
/// a task under Bulleted list.
fn other_list_marker(format: LineFormat, line: &str) -> Option<usize> {
    match format {
        LineFormat::Tasks => BULLETS
            .iter()
            .find(|bullet| line.starts_with(*bullet))
            .map(|bullet| bullet.len())
            .or_else(|| LineFormat::Numbers.existing(line)),
        LineFormat::Bullets => LineFormat::Tasks.existing(line),
        LineFormat::Quote | LineFormat::Numbers => None,
    }
}

/// The lines `selection` touches in `value`, each marked with `format`, or
/// unmarked when every one of them already is: the range of whole lines to
/// replace, its new text, and the selection after, over the same lines.
pub(crate) fn format_lines(
    value: &str,
    selection: Range<usize>,
    format: LineFormat,
) -> (Range<usize>, String, Range<usize>) {
    let Range { start, end } = line_range(value, &selection);
    let lines: Vec<&str> = value[start..end].split('\n').collect();
    let all_marked = lines.iter().all(|line| format.existing(line).is_some());
    let text = lines
        .iter()
        .enumerate()
        .map(|(index, line)| match (all_marked, format.existing(line)) {
            (true, Some(marker)) => line[marker..].to_string(),
            // Lines already marked are not marked twice.
            (false, Some(_)) => (*line).to_string(),
            // Another list's item becomes this one's rather than nesting
            // its marker: a bullet a task, a task a bullet.
            (_, None) if let Some(other) = other_list_marker(format, line) => {
                format!("{}{}", format.marker(index), &line[other..])
            }
            (_, None) => format!("{}{line}", format.marker(index)),
        })
        .collect::<Vec<_>>()
        .join("\n");
    let after = start..start + text.len();
    (start..end, text, after)
}

/// After a newline typed at `cursor` in `value` under a code fence that
/// opens a block (```` ``` ````, ```` ```rust ```` or a longer fence, for
/// code that holds fences) that nothing after it closes, the closing fence
/// to put below the cursor, as code editors close a bracket.
pub(crate) fn close_fence(value: &str, cursor: usize) -> Option<String> {
    let before = value.get(..cursor)?.strip_suffix('\n')?;
    let line_start = before.rfind('\n').map_or(0, |at| at + 1);
    let line = before[line_start..].trim_end();
    let run = line.len() - line.trim_start_matches('`').len();
    if run < 3
        || !line[run..]
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '+' | '-' | '#' | '.' | '_'))
    {
        return None;
    }
    // This fence opens a block when none is open above it, and the block
    // is already closed when a fence below closes it. Text after the caret
    // on its line would be glued to the closing fence, which then opens a
    // block instead.
    if matty_markdown::Fences::open_at_end(&before[..line_start]) {
        return None;
    }
    let rest = &value[cursor..];
    let mut fences = matty_markdown::Fences::new();
    fences.code_line(line);
    for below in rest.lines() {
        fences.code_line(below);
    }
    (fences.is_open() && (rest.is_empty() || rest.starts_with('\n')))
        .then(|| format!("\n{}", "`".repeat(run)))
}

/// After a newline typed at `cursor` in `value`, the edit that continues
/// the list or quote on the line above, as Slack, Discord and GitHub do:
/// the next item's marker, or, under an item left empty, that marker taken
/// away to end the list. The range to replace and its text. Lines in a code
/// block are left as typed.
pub(crate) fn continue_list(value: &str, cursor: usize) -> Option<(Range<usize>, String)> {
    let before = value.get(..cursor)?.strip_suffix('\n')?;
    let line_start = before.rfind('\n').map_or(0, |at| at + 1);
    if matty_markdown::Fences::open_at_end(&before[..line_start]) {
        return None;
    }
    let line = &before[line_start..];
    let indent = line.len() - line.trim_start_matches([' ', '\t']).len();
    let (marker, rest) = list_marker(&line[indent..])?;
    let after = value[cursor..].split('\n').next().unwrap_or_default();
    // Enter at the start of an item's text moves it to a new item; only
    // a newline under a really empty item ends the list.
    if rest.trim().is_empty() && after.trim().is_empty() {
        // An empty item ends the list: its marker goes, and its line stays
        // blank, so the text after is not read as part of the last item.
        return Some((line_start..line_start + line.len(), String::new()));
    }
    let next = match marker {
        Marker::Number(number, delimiter) => format!("{}{delimiter} ", number + 1),
        Marker::Fixed(fixed) => fixed.to_string(),
    };
    Some((cursor..cursor, format!("{}{next}", &line[..indent])))
}

enum Marker<'a> {
    Number(u64, char),
    /// Repeats as it is: a bullet, a task box (left unticked) or a quote.
    Fixed(&'a str),
}

/// The list or quote marker `line` starts with, and the text after it.
fn list_marker(line: &str) -> Option<(Marker<'_>, &str)> {
    for bullet in BULLETS {
        if let Some(rest) = line.strip_prefix(bullet) {
            for task in ["[ ] ", "[x] ", "[X] "] {
                if let Some(rest) = rest.strip_prefix(task) {
                    let fixed = &line[..bullet.len()];
                    return Some((Marker::Fixed(task_marker(fixed)), rest));
                }
            }
            return Some((Marker::Fixed(&line[..bullet.len()]), rest));
        }
    }
    if let Some(rest) = line.strip_prefix("> ") {
        return Some((Marker::Fixed("> "), rest));
    }
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 9 {
        return None;
    }
    let delimiter = line[digits..]
        .chars()
        .next()
        .filter(|c| *c == '.' || *c == ')')?;
    let rest = line[digits + 1..].strip_prefix(' ')?;
    let number = line[..digits].parse().ok()?;
    Some((Marker::Number(number, delimiter), rest))
}

/// Tab or Shift+Tab on list lines (#1521): every line `selection` touches
/// nested one level, or lifted one level, as Slack and Teams do. A level is
/// the item's marker width, so Markdown reads it as nested; a numbered item
/// nested starts again at 1. `None`, so the key keeps its job, unless every
/// line is a list item outside code and, for Shift+Tab, one is indented.
/// The range replaced, its text, and the selection after.
pub(crate) fn indent_lines(
    value: &str,
    selection: Range<usize>,
    outdent: bool,
) -> Option<(Range<usize>, String, Range<usize>)> {
    let range = line_range(value, &selection);
    if in_code(value, range.start) {
        return None;
    }
    // A level deeper than the item above would read as a code block: the
    // first line nests at most one step under the list line before it.
    let deepest = value[..range.start]
        .strip_suffix('\n')
        .map(|above| above.rsplit('\n').next().unwrap_or(above))
        .and_then(|above| {
            let indent = above.len() - above.trim_start_matches(' ').len();
            let (marker, rest) = list_marker(&above[indent..])?;
            Some(match marker {
                Marker::Fixed("> ") => return None,
                Marker::Number(..) => above.len() - rest.len(),
                Marker::Fixed(_) => indent + 2,
            })
        });
    let mut lines = Vec::new();
    let mut moved = false;
    // How far the first line's start and the whole text moved, for the
    // selection after.
    let mut first_shift: isize = 0;
    for (index, line) in value[range.clone()].split('\n').enumerate() {
        let indent = line.len() - line.trim_start_matches(' ').len();
        let (marker, rest) = list_marker(&line[indent..])?;
        // A bullet's level is its two characters, even under a task box.
        let width = match marker {
            Marker::Number(..) => line.len() - indent - rest.len(),
            Marker::Fixed(_) => 2,
        };
        let (text, shift) = match (marker, outdent) {
            (Marker::Fixed("> "), _) => return None,
            (_, true) => {
                let lift = indent.min(width);
                (line[lift..].to_string(), -(lift as isize))
            }
            (Marker::Number(_, delimiter), false) => {
                let item = format!("1{delimiter} ");
                let added = width + item.len();
                (
                    format!("{}{}{item}{rest}", &line[..indent], " ".repeat(width)),
                    added as isize - width as isize,
                )
            }
            (Marker::Fixed(_), false) => (format!("{}{line}", " ".repeat(width)), width as isize),
        };
        if index == 0 && !outdent && deepest.is_none_or(|deepest| indent + width > deepest) {
            return None;
        }
        moved |= shift != 0;
        if index == 0 {
            first_shift = shift;
        }
        lines.push(text);
    }
    if !moved {
        return None;
    }
    let text = lines.join("\n");
    let total = text.len() as isize - range.len() as isize;
    let at = |offset: usize, shift: isize| {
        offset
            .saturating_add_signed(shift)
            .max(range.start)
            .min(range.start + text.len())
    };
    let after = if selection.is_empty() {
        let caret = at(selection.start, first_shift);
        caret..caret
    } else {
        at(selection.start, first_shift)..at(selection.end, total)
    };
    Some((range, text, after))
}

/// The next task's marker after a task under `bullet`: always unticked.
fn task_marker(bullet: &str) -> &'static str {
    match bullet {
        "* " => "* [ ] ",
        "+ " => "+ [ ] ",
        _ => "- [ ] ",
    }
}

/// The whole lines `selection` touches in `value`: their range.
fn line_range(value: &str, selection: &Range<usize>) -> Range<usize> {
    let start = value[..selection.start.min(value.len())]
        .rfind('\n')
        .map_or(0, |at| at + 1);
    let end = value[selection.end.min(value.len())..]
        .find('\n')
        .map_or(value.len(), |at| selection.end + at);
    start..end
}

/// How many `#` start `line` as a Markdown heading, with the space after.
fn heading_marker(line: &str) -> Option<usize> {
    let hashes = line.chars().take_while(|c| *c == '#').count();
    ((1..=6).contains(&hashes) && line[hashes..].starts_with(' ')).then_some(hashes + 1)
}

/// The lines `selection` touches in `value` set to heading `level`, or to
/// normal text for 0, whatever they were: the text style menu, as in the
/// official client. The range replaced, its new text, the selection after.
pub(crate) fn heading_lines(
    value: &str,
    selection: Range<usize>,
    level: usize,
) -> (Range<usize>, String, Range<usize>) {
    let range = line_range(value, &selection);
    let marker = if level == 0 {
        String::new()
    } else {
        format!("{} ", "#".repeat(level.min(6)))
    };
    let text = value[range.clone()]
        .split('\n')
        .map(|line| {
            let bare = &line[heading_marker(line).unwrap_or(0)..];
            format!("{marker}{bare}")
        })
        .collect::<Vec<_>>()
        .join("\n");
    let after = range.start..range.start + text.len();
    (range, text, after)
}

/// How "Change case" rewrites selected text (#1838).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Case {
    Lower,
    Upper,
    Sentence,
}

/// `text` in `case`, leaving alone what changing would break: code spans,
/// link addresses, bare web addresses, @mentions, ~channels and :emoji:.
/// Sentence case starts the text and each sentence with a capital.
pub(crate) fn change_case(text: &str, case: Case) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.char_indices().peekable();
    // Sentence case: the next letter starts a sentence.
    let mut starts = true;
    let kept_word = |c: char| c.is_alphanumeric() || matches!(c, '.' | '_' | '-');
    while let Some((at, c)) = chars.next() {
        let rest = &text[at..];
        let previous = text[..at].chars().next_back();
        let word_start = previous.is_none_or(|p| !kept_word(p));
        let kept_len = if c == '`' {
            rest[1..].find('`').map_or(rest.len(), |end| end + 2)
        } else if rest.starts_with("](") {
            rest.find(')').map_or(rest.len(), |end| end + 1)
        } else if rest.starts_with("https://") || rest.starts_with("http://") {
            rest.find(char::is_whitespace).unwrap_or(rest.len())
        } else if matches!(c, '@' | '~') && word_start {
            1 + rest[1..]
                .find(|c: char| !kept_word(c))
                .unwrap_or(rest.len() - 1)
        } else if c == ':' {
            rest[1..]
                .find(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '_' | '+' | '-')))
                .filter(|end| *end > 0 && rest[1 + end..].starts_with(':'))
                .map_or(0, |end| end + 2)
        } else {
            0
        };
        if kept_len > 0 {
            out.push_str(&rest[..kept_len]);
            while chars.peek().is_some_and(|(next, _)| *next < at + kept_len) {
                chars.next();
            }
            if c != '`' && c != ']' {
                starts = false;
            }
            continue;
        }
        match case {
            Case::Lower => out.extend(c.to_lowercase()),
            Case::Upper => out.extend(c.to_uppercase()),
            Case::Sentence => {
                if c.is_alphabetic() {
                    if starts {
                        out.extend(c.to_uppercase());
                    } else {
                        out.extend(c.to_lowercase());
                    }
                    starts = false;
                } else {
                    out.push(c);
                    if matches!(c, '.' | '!' | '?' | '\n') {
                        starts = true;
                    }
                }
            }
        }
    }
    out
}

/// The text style menu's items: normal text and headings 1 to 6, each
/// setting the lines under `composer`'s selection, then the case changes,
/// which do nothing without a selection (the menu is built once).
pub(crate) fn heading_menu(composer: &Entity<ComposerState>, cx: &mut App) -> Entity<MenuState> {
    let items = heading_items(composer);
    cx.new(|cx| {
        MenuState::new(items, cx)
            .compact()
            .consume_dismissing_press()
    })
}

fn heading_items(composer: &Entity<ComposerState>) -> Vec<MenuItem> {
    let menu = t!("format-text-style");
    let items = (0..=6usize).map(|level| {
        let composer = composer.clone();
        let label = if level == 0 {
            t!("format-normal-text")
        } else {
            t!("format-heading-level", level = level)
        };
        let id = format!("composer.format.style.{level}");
        menu_commands::act_in(&menu, id, label, move |_, window, cx| {
            composer.update(cx, |composer, cx| {
                let value = composer.value(cx);
                let (range, text, selection) = heading_lines(&value, composer.selection(cx), level);
                let after = selection.end..selection.end;
                put(composer, range, text, after, window, cx);
                composer.focus(window, cx);
            })
        })
    });
    let mut items: Vec<MenuItem> = items.collect();
    // Change case (#1838): the selection, kept selected.
    items.push(MenuItem::separator());
    let cases = [
        ("lower", t!("format-case-lower"), Case::Lower),
        ("upper", t!("format-case-upper"), Case::Upper),
        ("sentence", t!("format-case-sentence"), Case::Sentence),
    ];
    for (name, label, case) in cases {
        let composer = composer.clone();
        let id = format!("composer.format.case.{name}");
        let run = move |_: &_, window: &mut Window, cx: &mut App| {
            composer.update(cx, |composer, cx| {
                let value = composer.value(cx);
                let range = composer.selection(cx);
                if let Some(selected) = value.get(range.clone()).filter(|text| !text.is_empty()) {
                    let text = change_case(selected, case);
                    let after = range.start..range.start + text.len();
                    put(composer, range, text, after, window, cx);
                }
                composer.focus(window, cx);
            })
        };
        items.push(menu_commands::act_in(&menu, id, label, run));
    }
    items
}

/// What the formatting bar adds to `composer`, for the command palette:
/// a table, a checklist and the text styles. The rest of the bar has keymap
/// rows ([`on_format_actions`]).
pub(crate) fn commands(composer: &Entity<ComposerState>, cx: &App) -> Vec<ChannelCommand> {
    let state = composer.read(cx);
    let selection = state.selection(cx);
    let table = table_label(state, cx);
    let tasks = |composer: &mut ComposerState, window: &mut Window, cx: &mut Context<_>| {
        toggle_lines(composer, LineFormat::Tasks, window, cx)
    };
    let extras: [(&str, SharedString, Edit); 2] = [
        ("composer.format.table", table, Rc::new(insert_table)),
        ("composer.format.tasks", t!("format-tasks"), Rc::new(tasks)),
    ];
    let mut commands: Vec<ChannelCommand> = extras
        .into_iter()
        .map(|(id, label, edit)| {
            let run = edits(composer, edit);
            ChannelCommand {
                id: id.into(),
                label,
                run: Rc::new(move |window, cx| run(&(), window, cx)),
            }
        })
        .collect();
    commands.extend(menu_commands::record(|| heading_items(composer)));
    // Changing case needs words selected.
    if selection.is_empty() {
        commands.retain(|command| !command.id.starts_with("composer.format.case."));
    }
    commands
}

/// The keymap's format rows on `element`, which holds `composer`, so the
/// palette can run them; the same toggles as the keys and the bar. The
/// composer still reads Mattermost's and Slack's other keys for them itself
/// ([`super::apply_format`]).
pub(crate) fn on_format_actions<E: InteractiveElement>(
    element: E,
    composer: &Entity<ComposerState>,
) -> E {
    fn inline<A>(
        composer: &Entity<ComposerState>,
        before: &'static str,
        after: &'static str,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static + use<A> {
        let composer = composer.clone();
        move |_, window, cx| {
            composer.update(cx, |composer, cx| {
                toggle_format(composer, before, after, window, cx)
            })
        }
    }
    fn lines<A>(
        composer: &Entity<ComposerState>,
        format: LineFormat,
    ) -> impl Fn(&A, &mut Window, &mut App) + 'static + use<A> {
        let composer = composer.clone();
        move |_, window, cx| {
            composer.update(cx, |composer, cx| {
                toggle_lines(composer, format, window, cx)
            })
        }
    }
    use crate::actions::*;
    element
        .on_action(inline::<FormatBold>(composer, "**", "**"))
        .on_action(inline::<FormatItalic>(composer, "_", "_"))
        .on_action(inline::<FormatStrike>(composer, "~~", "~~"))
        .on_action(inline::<FormatCode>(composer, "`", "`"))
        .on_action(inline::<FormatCodeBlock>(composer, FENCE_OPEN, FENCE_CLOSE))
        .on_action(inline::<InsertLink>(composer, "[", "](url)"))
        .on_action(lines::<FormatQuote>(composer, LineFormat::Quote))
        .on_action(lines::<FormatBullets>(composer, LineFormat::Bullets))
        .on_action(lines::<FormatNumbers>(composer, LineFormat::Numbers))
}

/// Marks or unmarks the lines the composer's selection touches.
pub(crate) fn toggle_lines(
    composer: &mut ComposerState,
    format: LineFormat,
    window: &mut Window,
    cx: &mut Context<ComposerState>,
) {
    let value = composer.value(cx);
    let (range, text, selection) = format_lines(&value, composer.selection(cx), format);
    let after = selection.end..selection.end;
    put(composer, range, text, after, window, cx);
}

/// What a typed character wraps a selection in (#1573): `*` italic,
/// `_` italic, `~` strikethrough (Mattermost's is doubled), `` ` `` code,
/// and brackets, as code editors do. Quotes are left to type over the
/// selection, which is what people more often mean by them.
pub(crate) fn typed_wrap(typed: &str) -> Option<(&'static str, &'static str)> {
    Some(match typed {
        "*" => ("*", "*"),
        "_" => ("_", "_"),
        "~" => ("~~", "~~"),
        "`" => ("`", "`"),
        "(" => ("(", ")"),
        "[" => ("[", "]"),
        _ => return None,
    })
}

/// `range` of `value` without the whitespace at its ends; `None` when
/// nothing else is selected.
fn trimmed(value: &str, range: Range<usize>) -> Option<Range<usize>> {
    let selected = value.get(range.clone())?;
    let start = range.start + (selected.len() - selected.trim_start().len());
    let end = range.start + selected.trim_end().len();
    (start < end).then_some(start..end)
}

/// Typing `*`, `_`, `~`, `` ` ``, `(` or `[` with words selected wraps them, as Slack
/// and code editors do, rather than typing over them (#1573). The typed
/// character decides, not the key, so every keyboard layout gets it.
pub(crate) fn wrap_typed_mark(
    composer: &Entity<ComposerState>,
    input: &Entity<crate::ui::input::TextareaState>,
    keystroke: &gpui_kit::Keystroke,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let mods = &keystroke.modifiers;
    if mods.control || mods.platform {
        return false;
    }
    let Some((before, after)) = keystroke.key_char.as_deref().and_then(typed_wrap) else {
        return false;
    };
    // Many layouts type `[` with AltGr, which arrives as Alt; Alt with the
    // other marks is a shortcut (Shift+Alt+9 quotes the lines).
    if mods.alt && before != "[" {
        return false;
    }
    let (range, value) = {
        let input = input.read(cx);
        (input.selected_range(), input.value())
    };
    // Spaces a word-wise selection takes along stay outside the marks,
    // where Markdown needs them.
    // Inline marks don't span lines in Markdown.
    let Some(words) = trimmed(&value, range).filter(|words| {
        value
            .get(words.clone())
            .is_some_and(|text| !text.contains('\n'))
    }) else {
        return false;
    };
    if in_code(&value, words.start) {
        return false;
    }
    // The key arrives inside the composer's own update.
    let (composer, input) = (composer.clone(), input.clone());
    window.defer(cx, move |window, cx| {
        input.update(cx, |input, cx| input.set_selected_range(words, cx));
        composer.update(cx, |composer, cx| {
            composer.wrap_selection(before, after, window, cx)
        });
    });
    true
}

/// The cells of table row `line` that starts at `offset` in the text: each
/// cell's span between its pipes, absolute. An escaped `\|` is text.
fn table_cells(line: &str, offset: usize) -> Vec<Range<usize>> {
    let mut pipes = Vec::new();
    let mut escaped = false;
    for (at, c) in line.char_indices() {
        match c {
            '\\' if !escaped => {
                escaped = true;
                continue;
            }
            '|' if !escaped => pipes.push(offset + at),
            _ => {}
        }
        escaped = false;
    }
    pipes.windows(2).map(|pair| pair[0] + 1..pair[1]).collect()
}

/// The Markdown table around `caret`: its lines as (start, text), from
/// the first to the last row, and which of them holds the caret. `None`
/// outside a table or inside code.
fn table_around(value: &str, caret: usize) -> Option<(Vec<(usize, &str)>, usize)> {
    if in_code(value, caret) {
        return None;
    }
    table_lines(value, caret)
}

/// [`table_around`], in code too.
fn table_lines(value: &str, caret: usize) -> Option<(Vec<(usize, &str)>, usize)> {
    let rows = placed_lines(value);
    let here = rows.iter().rposition(|(start, _)| *start <= caret)?;
    let is_row = |line: &str| line.trim_start().starts_with('|');
    if !is_row(rows[here].1) {
        return None;
    }
    let table = run_around(&rows, here, is_row);
    // A lone line of pipes is not a table.
    if table.len() == 1 {
        return None;
    }
    let row = here - table.start;
    Some((rows[table].to_vec(), row))
}

/// Which cell of the table row `(start, line)` holds `caret`; the last one
/// when it is in none.
fn column_at((start, line): (usize, &str), caret: usize) -> usize {
    let cells = table_cells(line, start);
    cells
        .iter()
        .position(|cell| cell.start <= caret && caret <= cell.end)
        .unwrap_or(cells.len().saturating_sub(1))
}

/// How many cells the widest of a table's `rows` has.
fn widest(rows: &[(usize, &str)]) -> usize {
    let cells = rows.iter().map(|(_, line)| table_cells(line, 0).len());
    cells.max().unwrap_or(0)
}

/// The length of `lines` with their line breaks.
fn length_of(lines: &[String]) -> usize {
    lines.iter().map(|line| line.len() + 1).sum()
}

/// A table grown by a row under the caret's, or a column after the
/// caret's (#1837), tidied as [`tidy_table`] does, with the caret in the new
/// cell. A row added on the header goes under the delimiter row. Returns
/// the table's span in `value`, its new text, and the caret. `None`
/// outside a table or inside code.
pub(crate) fn grow_table(
    value: &str,
    caret: usize,
    column: bool,
) -> Option<(Range<usize>, String, usize)> {
    let (rows, here) = table_around(value, caret)?;
    let span = span_of(&rows);
    let has_delimiter = has_delimiter(&rows);
    let mut lines: Vec<String> = rows.iter().map(|(_, line)| line.to_string()).collect();
    // Where the new cell's space is in the edited table, from its start.
    let new_caret = if column {
        let index = column_at(rows[here], caret);
        let mut caret_at = 0;
        let mut offset = 0;
        for (row, (_, line)) in rows.iter().enumerate() {
            let cells = table_cells(line, 0);
            let delimiter = has_delimiter && row == 1;
            let cell = if delimiter { " --- |" } else { "  |" };
            // After the caret's column, or at the end of a shorter row.
            let at = cells
                .get(index)
                .or(cells.last())
                .map_or(line.len(), |cell| cell.end + 1);
            let mut edited = line.to_string();
            edited.insert_str(at.min(edited.len()), cell);
            if row == here {
                caret_at = offset + at + 1;
            }
            offset += edited.len() + 1;
            lines[row] = edited;
        }
        caret_at
    } else {
        let columns = widest(&rows).max(1);
        let under = if has_delimiter && here <= 1 { 1 } else { here };
        lines.insert(under + 1, format!("|{}", "  |".repeat(columns)));
        length_of(&lines[..=under]) + 2
    };
    let mut edited = value.to_string();
    edited.replace_range(span.clone(), &lines.join("\n"));
    let (tidy_span, text, caret) = tidy_table(&edited, span.start + new_caret)?;
    debug_assert_eq!(tidy_span.start, span.start);
    Some((span, text, caret))
}

/// A table with the caret's row or column taken out (#2022), tidied as
/// [`tidy_table`] does, with the caret in the cell that took its place.
/// The header row, the delimiter row and a table's only column stay.
/// Returns the table's span in `value`, its new text, and the caret.
/// `None` when there is nothing to take out, outside a table or inside
/// code.
pub(crate) fn shrink_table(
    value: &str,
    caret: usize,
    column: bool,
) -> Option<(Range<usize>, String, usize)> {
    let (rows, here) = table_around(value, caret)?;
    let span = span_of(&rows);
    let has_delimiter = has_delimiter(&rows);
    let index = column_at(rows[here], caret);
    let mut lines: Vec<String> = rows.iter().map(|(_, line)| line.to_string()).collect();
    let (caret_row, caret_column) = if column {
        let columns = widest(&rows);
        if columns <= 1 {
            return None;
        }
        for line in &mut lines {
            // The cell's text and the pipe that closes it.
            if let Some(cell) = table_cells(line, 0).get(index) {
                line.replace_range(cell.start..=cell.end, "");
            }
        }
        (here, index.min(columns - 2))
    } else {
        if here == 0 || (has_delimiter && here == 1) {
            return None;
        }
        lines.remove(here);
        let below = here.min(lines.len() - 1);
        // Under the delimiter with no body row left: back to the header.
        let row = if has_delimiter && below == 1 {
            0
        } else {
            below
        };
        (row, index)
    };
    let offset = length_of(&lines[..caret_row])
        + table_cells(&lines[caret_row], 0)
            .get(caret_column)
            .map_or(0, |cell| cell.start);
    let mut edited = value.to_string();
    edited.replace_range(span.clone(), &lines.join("\n"));
    let (_, text, caret) = tidy_table(&edited, span.start + offset)?;
    Some((span, text, caret))
}

/// Changes the text around the composer's caret as `change` works it out:
/// the part to replace, its new text and the caret after.
fn change_around_caret(
    change: impl Fn(&str, usize) -> Option<(Range<usize>, String, usize)> + 'static,
) -> Edit {
    Rc::new(move |composer, window, cx| {
        let (value, at) = (composer.value(cx), composer.selection(cx).end);
        if let Some((range, text, caret)) = change(&value, at) {
            put(composer, range, text, caret..caret, window, cx);
        }
    })
}

/// Whether the second of a table's `rows` is its delimiter row.
fn has_delimiter(rows: &[(usize, &str)]) -> bool {
    rows.get(1).is_some_and(|(_, line)| is_delimiter(line))
}

/// Whether table row `line` is the delimiter row (`| --- | :-: |`).
fn is_delimiter(line: &str) -> bool {
    let cells = table_cells(line, 0);
    !cells.is_empty()
        && cells.iter().all(|cell| {
            let cell = line[cell.clone()].trim();
            !cell.is_empty() && cell.trim_matches(':').chars().all(|c| c == '-')
        })
}

/// The table around `caret`, its pipes lined up: every row given as many
/// cells as the widest, each column padded to its longest cell, and a
/// delimiter row added under the header when missing or fixed when short.
/// Alignment colons stay. Returns the table's span in `value`, its tidy
/// text, and where the caret goes: the same cell, at the same place in its
/// text. `None` outside a table or inside code.
pub(crate) fn tidy_table(value: &str, caret: usize) -> Option<(Range<usize>, String, usize)> {
    let (rows, here) = table_around(value, caret)?;
    let span = span_of(&rows);
    // Each row's cells, trimmed, and where the caret sits: (row, cell,
    // offset into the cell's text).
    let mut at = None;
    let mut cells: Vec<Vec<String>> = Vec::new();
    for (index, (start, line)) in rows.iter().enumerate() {
        let mut row = Vec::new();
        let mut ranges = table_cells(line, *start);
        // A last cell left open (`| a | b`) is still a cell.
        let end = start + line.trim_end().len();
        let opened = ranges
            .last()
            .map_or(start + line.find('|').unwrap_or(0) + 1, |cell| cell.end + 1);
        if opened < end {
            ranges.push(opened..end);
        }
        for (column, range) in ranges.iter().enumerate() {
            let raw = &value[range.clone()];
            let lead = raw.len() - raw.trim_start().len();
            let text = raw.trim();
            if index == here && range.start <= caret && caret <= range.end {
                let offset = caret.saturating_sub(range.start + lead).min(text.len());
                let offset = (0..=offset)
                    .rev()
                    .find(|at| text.is_char_boundary(*at))
                    .unwrap_or(0);
                at = Some((index, column, offset));
            }
            row.push(text.to_string());
        }
        cells.push(row);
    }
    let columns = cells.iter().map(Vec::len).max()?.max(1);
    let has_delimiter = has_delimiter(&rows);
    let alignments: Vec<(bool, bool)> = (0..columns)
        .map(|column| {
            let cell = has_delimiter
                .then(|| cells[1].get(column))
                .flatten()
                .map_or("", String::as_str);
            (cell.starts_with(':'), cell.len() > 1 && cell.ends_with(':'))
        })
        .collect();
    let body: Vec<(usize, &Vec<String>)> = cells
        .iter()
        .enumerate()
        .filter(|(index, _)| !(has_delimiter && *index == 1))
        .collect();
    let widths: Vec<usize> = (0..columns)
        .map(|column| {
            body.iter()
                .filter_map(|(_, row)| row.get(column))
                .map(|cell| cell.chars().count())
                .max()
                .unwrap_or(0)
                .max(3)
        })
        .collect();
    let render = |row: &[String]| -> (String, Vec<usize>) {
        let mut line = String::from("|");
        let mut starts = Vec::new();
        for (column, width) in widths.iter().enumerate() {
            let cell = row.get(column).map_or("", String::as_str);
            line.push(' ');
            starts.push(line.len());
            line.push_str(cell);
            line.push_str(&" ".repeat(width - cell.chars().count()));
            line.push_str(" |");
        }
        (line, starts)
    };
    let colon = |on: bool| if on { ":" } else { "" };
    let delimiter: String = widths
        .iter()
        .zip(&alignments)
        .map(|(width, &(left, right))| {
            let dashes = "-".repeat(width - usize::from(left) - usize::from(right));
            format!(" {}{dashes}{} |", colon(left), colon(right))
        })
        .collect();
    let mut text = String::new();
    let mut new_caret = None;
    for (index, row) in cells.iter().enumerate() {
        if index == 1 && has_delimiter {
            text.push_str(&format!("\n|{delimiter}"));
            continue;
        }
        if index > 0 {
            text.push('\n');
        }
        let (line, starts) = render(row);
        match at {
            Some((caret_row, column, offset)) if caret_row == index => {
                new_caret = starts
                    .get(column)
                    .map(|start| span.start + text.len() + start + offset);
            }
            // Past the row's last pipe: the end of the same row.
            None if index == here => new_caret = Some(span.start + text.len() + line.len()),
            _ => {}
        }
        text.push_str(&line);
        if index == 0 && !has_delimiter {
            text.push_str(&format!("\n|{delimiter}"));
        }
    }
    let caret = new_caret.unwrap_or(span.start + text.len());
    Some((span, text, caret))
}

/// A new table row: where it goes and its text.
type RowInsert = (usize, String);

/// Where Tab (or Shift+Tab, `back`) at `selection` in a Markdown table
/// goes: the next or previous cell's text, selected, skipping the
/// delimiter row. Tab in the last cell adds a row: the insertion and the
/// caret after it. `None` outside a table.
pub(crate) fn table_tab(
    value: &str,
    selection: &Range<usize>,
    back: bool,
) -> Option<(Option<RowInsert>, Range<usize>)> {
    let caret = selection.start;
    let (rows, here) = table_lines(value, caret)?;
    let cells: Vec<Range<usize>> = rows
        .iter()
        .filter(|(_, line)| !is_delimiter(line))
        .flat_map(|(start, line)| table_cells(line, *start))
        .collect();
    let current = match cells
        .iter()
        .position(|cell| cell.start <= caret && caret <= cell.end)
    {
        Some(current) => current,
        // Just past a row's closing pipe, where typing a row ends, counts
        // as its last cell.
        None => {
            let row_cells = table_cells(rows[here].1, rows[here].0);
            let last_cell = row_cells.last()?;
            if caret < last_cell.end {
                return None;
            }
            cells.iter().position(|cell| cell == last_cell)?
        }
    };
    let text_of = |cell: &Range<usize>| {
        let inner = &value[cell.clone()];
        let start = cell.start + (inner.len() - inner.trim_start().len());
        let end = cell.start + inner.trim_end().len();
        if start < end {
            start..end
        } else {
            let at = (cell.start + 1).min(cell.end);
            at..at
        }
    };
    if back {
        // Shift+Tab from the first cell leaves the composer as usual.
        let previous = current.checked_sub(1)?;
        return Some((None, text_of(&cells[previous])));
    }
    if let Some(next) = cells.get(current + 1) {
        return Some((None, text_of(next)));
    }
    let (start, line) = *rows.last()?;
    let columns = table_cells(line, 0).len().max(1);
    let at = start + line.len();
    let row = format!("\n{}|", "|  ".repeat(columns));
    let caret = at + 3;
    Some((Some((at, row)), caret..caret))
}

/// Tab or Shift+Tab with the caret on list lines: nests or lifts them
/// (see `indent_lines`) and reports whether it took the key. `input` is the
/// composer's text, read here because the composer itself is mid-update.
pub(crate) fn indent_key(
    composer: &Entity<ComposerState>,
    input: &Entity<crate::ui::input::TextareaState>,
    keystroke: &gpui_kit::Keystroke,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    let mods = &keystroke.modifiers;
    // Ctrl+Tab and Ctrl+Shift+Tab switch servers.
    if keystroke.key != "tab" || mods.control || mods.alt || mods.platform {
        return false;
    }
    let (value, selection) = {
        let input = input.read(cx);
        (input.value(), input.selected_range())
    };
    let table = if in_code(&value, selection.start) {
        None
    } else {
        table_tab(&value, &selection, mods.shift)
    };
    if let Some((insert, after)) = table {
        let input = input.clone();
        window.defer(cx, move |window, cx| {
            input.update(cx, |input, cx| {
                if let Some((at, row)) = insert {
                    input.set_selected_range(at..at, cx);
                    input.replace(row, window, cx);
                }
                input.set_selected_range(after, cx);
            });
        });
        return true;
    }
    let Some((range, text, after)) = indent_lines(&value, selection, mods.shift) else {
        return false;
    };
    let composer = composer.clone();
    window.defer(cx, move |window, cx| {
        composer.update(cx, |composer, cx| {
            put(composer, range, text, after, window, cx)
        });
    });
    true
}

/// Continues the list or quote above the composer's cursor, after a
/// newline (see `continue_list`).
pub(crate) fn continue_list_at_cursor(
    composer: &mut ComposerState,
    window: &mut Window,
    cx: &mut Context<ComposerState>,
) {
    let selection = composer.selection(cx);
    if !selection.is_empty() {
        return;
    }
    let value = composer.value(cx);
    if let Some(fence) = close_fence(&value, selection.start) {
        put(composer, selection.clone(), fence, selection, window, cx);
        return;
    }
    let Some((range, text)) = continue_list(&value, selection.start) else {
        return;
    };
    // Every edit ends at or before the cursor, which stays after it.
    let cursor = selection.start - range.len() + text.len();
    put(composer, range, text, cursor..cursor, window, cx);
}

/// A button of the message box.
pub(crate) fn tool(
    id: &'static str,
    label: SharedString,
    glyph: LucideIcon,
    theme: &UiTheme,
) -> Button {
    ghost_icon(id, label).child(style::muted_icon(glyph, metrics::ICON_SMALL, theme))
}

/// A format a button applies to the composer.
type Edit = Rc<dyn Fn(&mut ComposerState, &mut Window, &mut Context<ComposerState>)>;

/// `edit` on `composer`, as a menu item or a button runs it: the text takes
/// focus back, with its selection as `edit` leaves it.
fn edits<E: 'static>(
    composer: &Entity<ComposerState>,
    edit: Edit,
) -> impl Fn(&E, &mut Window, &mut App) + 'static + use<E> {
    let composer = composer.clone();
    move |_, window, cx| {
        composer.update(cx, |composer, cx| {
            edit(composer, window, cx);
            composer.focus(window, cx);
        })
    }
}

/// The formatting bar's own controls on `composer`, in Mattermost's order
/// (bold, italic, strikethrough, heading; link, code, quote; lists). What
/// Matty adds is in "More formatting options" at any width; short of room,
/// the bar folds the highest ranks there too, keeping bold and italic
/// longest, as the web app does. The channel's, the thread's and the edit
/// composers share them (#683). `date` asks for the day to insert.
pub(crate) fn format_tools(
    composer: &Entity<ComposerState>,
    heading: &Entity<MenuState>,
    date: &Entity<super::jump_date::JumpDateDialog>,
) -> Vec<Tool> {
    let inline = |before: &'static str, after: &'static str| -> Edit {
        Rc::new(move |composer, window, cx| toggle_format(composer, before, after, window, cx))
    };
    let lines = |format: LineFormat| -> Edit {
        Rc::new(move |composer, window, cx| toggle_lines(composer, format, window, cx))
    };
    // A format with a keymap row, `binding`: a button, then that row in
    // the menu.
    let button = |(group, rank): (u8, u8),
                  id: &'static str,
                  (label, binding): (fn() -> SharedString, &'static str),
                  glyph: LucideIcon,
                  run: Edit| {
        let (composer, folded, edit) = (composer.clone(), composer.clone(), run.clone());
        Tool::new(
            group,
            rank,
            move |_, cx| {
                let button = tool(id, label(), glyph, UiTheme::read(cx));
                let tip = crate::actions::tooltip_text(&label(), binding);
                let button = button.on_click(edits(&composer, run.clone()));
                Some(style::tipped(format!("{id}.tip"), tip, button).into_any_element())
            },
            move |_| {
                let row = menu_commands::act_bound(id, binding, edits(&folded, edit.clone()));
                Some(row.icon(glyph))
            },
        )
    };
    // One only the menu has, while `label` names it for the draft.
    let insert = |id: &'static str,
                  label: fn(&ComposerState, &App) -> Option<SharedString>,
                  glyph: LucideIcon,
                  run: Edit| {
        let composer = composer.clone();
        Tool::in_menu(Section::Insert, move |cx| {
            let label = label(composer.read(cx), cx)?;
            Some(menu_commands::act(id, label, edits(&composer, run.clone())).icon(glyph))
        })
    };
    let heading_tool = {
        let (heading, composer) = (heading.clone(), composer.clone());
        Tool::new(
            0,
            5,
            move |_, cx| {
                let theme = UiTheme::read(cx).clone();
                let letter = style::muted_icon(LucideIcon::LetterH, metrics::ICON_SMALL, &theme);
                let menu = Menu::new(&heading, t!("format-text-style"))
                    .trigger(letter)
                    .trigger_style_with(move |button| {
                        style_button(
                            button.aria_label(t!("format-text-style")),
                            false,
                            ButtonVariant::Ghost,
                            ButtonSize::IconSm,
                            &theme,
                        )
                    });
                let tip = t!("format-text-style");
                Some(style::tipped("composer.format.style.tip", tip, menu).into_any_element())
            },
            move |_| {
                let (id, items) = ("composer.format.style", heading_items(&composer));
                let menu = MenuItem::submenu(id, t!("format-text-style"), items);
                Some(menu.icon(LucideIcon::LetterH))
            },
        )
    };
    let code_block = {
        let (composer, run) = (composer.clone(), inline(FENCE_OPEN, FENCE_CLOSE));
        Tool::in_menu(Section::Insert, move |_| {
            Some(
                menu_commands::act_bound(
                    "composer.format.code-block",
                    "Code block", // i18n-ignore: a keymap row label
                    edits(&composer, run.clone()),
                )
                .icon(LucideIcon::SquareCode),
            )
        })
    };
    let date = {
        let (dialog, composer) = (date.clone(), composer.clone());
        Tool::in_menu(Section::Insert, move |_| {
            let command = super::jump_date::insert_command(&dialog, &composer);
            Some(menu_commands::of(command).icon(LucideIcon::CalendarDays))
        })
    };
    vec![
        button(
            (0, 0),
            "composer.bold",
            (|| t!("chan-bold"), "Bold"), // i18n-ignore: keymap action name
            LucideIcon::LetterB,
            inline("**", "**"),
        ),
        button(
            (0, 1),
            "composer.italic",
            (|| t!("chan-italic"), "Italic"), // i18n-ignore: keymap action name
            LucideIcon::Italic,
            inline("_", "_"),
        ),
        button(
            (0, 4),
            "composer.format.strike",
            (|| t!("format-strikethrough"), "Strikethrough"), // i18n-ignore: a keymap row label
            LucideIcon::Strikethrough,
            inline("~~", "~~"),
        ),
        heading_tool,
        button(
            (1, 6),
            "composer.format.link",
            (|| t!("format-link"), "Link"), // i18n-ignore: a keymap row label
            LucideIcon::Link,
            inline("[", "](url)"),
        ),
        button(
            (1, 7),
            "composer.code",
            (|| t!("chan-code"), "Inline code"), // i18n-ignore: keymap action name
            LucideIcon::Code,
            inline("`", "`"),
        ),
        button(
            (1, 8),
            "composer.format.quote",
            (|| t!("format-quote"), "Quote"), // i18n-ignore: a keymap row label
            LucideIcon::TextQuote,
            lines(LineFormat::Quote),
        ),
        button(
            (2, 9),
            "composer.format.bullets",
            (|| t!("format-bullets"), "Bulleted list"), // i18n-ignore: a keymap row label
            LucideIcon::List,
            lines(LineFormat::Bullets),
        ),
        button(
            (2, 10),
            "composer.format.numbers",
            (|| t!("format-numbers"), "Numbered list"), // i18n-ignore: a keymap row label
            LucideIcon::ListOrdered,
            lines(LineFormat::Numbers),
        ),
        code_block,
        insert(
            "composer.format.tasks",
            |_, _| Some(t!("format-tasks")),
            LucideIcon::ListChecks,
            lines(LineFormat::Tasks),
        ),
        // In a numbered list whose numbers are out of step.
        insert(
            "composer.format.renumber",
            |composer, cx| {
                renumber_list(&composer.value(cx), composer.selection(cx).end)
                    .map(|_| t!("format-renumber"))
            },
            LucideIcon::ListRestart,
            change_around_caret(renumber_list),
        ),
        insert(
            "composer.format.table",
            |composer, cx| Some(table_label(composer, cx)),
            LucideIcon::Table,
            Rc::new(insert_table),
        ),
        insert(
            "composer.format.table-row",
            |composer, cx| in_table(composer, cx).then(|| t!("format-table-row")),
            LucideIcon::BetweenHorizontalEnd,
            change_around_caret(|value, at| grow_table(value, at, false)),
        ),
        insert(
            "composer.format.table-column",
            |composer, cx| in_table(composer, cx).then(|| t!("format-table-column-add")),
            LucideIcon::BetweenVerticalEnd,
            change_around_caret(|value, at| grow_table(value, at, true)),
        ),
        insert(
            "composer.format.table-row-remove",
            |composer, cx| in_table(composer, cx).then(|| t!("format-table-row-remove")),
            LucideIcon::ListMinus,
            change_around_caret(|value, at| shrink_table(value, at, false)),
        ),
        insert(
            "composer.format.table-column-remove",
            |composer, cx| in_table(composer, cx).then(|| t!("format-table-column-remove")),
            LucideIcon::SquareMinus,
            change_around_caret(|value, at| shrink_table(value, at, true)),
        ),
        date,
    ]
}

/// Whether the caret is in a table.
fn in_table(composer: &ComposerState, cx: &App) -> bool {
    tidy_table(&composer.value(cx), composer.selection(cx).end).is_some()
}

/// What [`insert_table`] would do: in a table it tidies that one.
fn table_label(composer: &ComposerState, cx: &App) -> SharedString {
    if in_table(composer, cx) {
        t!("format-tidy-table")
    } else {
        t!("format-table")
    }
}

/// The message as it will post (#219), above a composer while its preview
/// is on and it holds something: the same Markdown pipeline the transcript
/// draws a sent post with. `id` names the box; its body is `<id>.body`.
pub(crate) fn preview_box(
    id: SharedString,
    height: gpui_kit::Pixels,
    previewing: bool,
    composer: &Entity<ComposerState>,
    cx: &App,
) -> Option<impl IntoElement + use<>> {
    let text = composer.read(cx).value(cx);
    if !previewing || text.is_empty() {
        return None;
    }
    let theme = UiTheme::read(cx).clone();
    let label = t!("chan-preview");
    let close = tool("composer.close-preview", label, LucideIcon::X, &theme)
        .size(ButtonSize::IconXs)
        .on_click(|_, window, cx| {
            window.dispatch_action(Box::new(crate::actions::TogglePreview), cx)
        });
    let header = h_flex()
        .pb(theme.space(1.))
        .text_color(theme.colors.muted_foreground)
        .justify_between()
        .child(t!("format-preview"))
        .child(close);
    let open = |url: &SharedString, _: &mut Window, cx: &mut App| cx.open_url(url);
    let body = crate::links::markdown_body(format!("{id}.body"), &text, &[], open, None, cx);
    Some(
        div()
            .id(id)
            .mb(theme.space(2.))
            .px(theme.space(3.))
            .py(theme.space(2.))
            .max_h(height.min(scaled(&theme, 240.)))
            .overflow_y_scroll()
            .rounded(theme.radius.lg)
            .border_1()
            .border_color(theme.colors.border)
            .bg(theme.colors.muted)
            .child(header)
            .child(body),
    )
}

#[cfg(test)]
mod tests {
    use super::indent_lines;

    #[test]
    fn a_pasted_list_drops_old_marks_and_follows_the_caret_s_list() {
        let text = "• Ada\r\n\n2. Grace\n- [ ] Linus\n  Ken  \n* 3. Tag";
        assert_eq!(
            super::listed_paste("", 0..0, text).as_deref(),
            Some("- Ada\n- Grace\n- Linus\n- Ken\n- Tag\n")
        );
        assert_eq!(
            super::listed_paste("Team: ", 6..6, "a\nb").as_deref(),
            Some("\n- a\n- b\n")
        );
        assert_eq!(
            super::listed_paste("1. ", 3..3, "a\nb").as_deref(),
            Some("\n1. a\n2. b\n")
        );
        assert_eq!(super::listed_paste("```\n", 4..4, "a\nb"), None);
        assert_eq!(super::listed_paste("", 0..0, " \n"), None);
    }

    #[test]
    fn tidy_table_lines_up_pipes_and_keeps_the_caret_in_its_cell() {
        let value = "Plan:\n\n|Name|Role|\n|-|:-:|\n| Ada | engineer|\n|Grace|admiral\n\nThanks";
        let caret = value.find("engineer").unwrap() + 3;
        let (range, text, after) = tidy_table(value, caret).unwrap();
        assert_eq!(
            text,
            "| Name  | Role     |\n\
             | ----- | :------: |\n\
             | Ada   | engineer |\n\
             | Grace | admiral  |"
        );
        assert_eq!(
            &value[range.clone()],
            "|Name|Role|\n|-|:-:|\n| Ada | engineer|\n|Grace|admiral"
        );
        let tidied = format!("{}{}{}", &value[..range.start], text, &value[range.end..]);
        assert_eq!(&tidied[after - 3..after + 5], "engineer");
        // Tidy is idempotent.
        let (_, again, _) = tidy_table(&tidied, after).unwrap();
        assert_eq!(again, text);
    }

    #[test]
    fn change_case_leaves_code_links_and_mentions_alone() {
        let text = "PLEASE ask @Ada.Lovelace in ~Town-Square about `Cargo Test`. SEE [The Notes](https://example.com/Notes) :Thumbsup: OK";
        assert_eq!(
            change_case(text, Case::Lower),
            "please ask @Ada.Lovelace in ~Town-Square about `Cargo Test`. see [the notes](https://example.com/Notes) :Thumbsup: ok"
        );
        assert_eq!(
            change_case(text, Case::Upper),
            "PLEASE ASK @Ada.Lovelace IN ~Town-Square ABOUT `Cargo Test`. SEE [THE NOTES](https://example.com/Notes) :Thumbsup: OK"
        );
        assert_eq!(
            change_case(
                "HELLO THERE. WHAT IS UP?\nfine, see https://Example.com/X",
                Case::Sentence
            ),
            "Hello there. What is up?\nFine, see https://Example.com/X"
        );
    }

    #[test]
    fn a_table_grows_a_row_or_a_column_with_the_caret_in_the_new_cell() {
        let value = "Plan:\n\n| Name | Role |\n| --- | --- |\n| Ada | engineer |\n\nThanks";
        let apply = |value: &str, (range, text, caret): (Range<usize>, String, usize)| {
            let grown = format!("{}{}{}", &value[..range.start], text, &value[range.end..]);
            (grown, caret)
        };
        // A row under the caret's; on the header it goes under the delimiter.
        let on_header = value.find("Name").unwrap();
        let (grown, caret) = apply(value, grow_table(value, on_header, false).unwrap());
        assert_eq!(
            grown,
            "Plan:\n\n| Name | Role     |\n| ---- | -------- |\n|      |          |\n\
             | Ada  | engineer |\n\nThanks"
        );
        let row = grown.find("|      |").unwrap();
        assert_eq!(caret, row + 2);
        // A column after the caret's, the delimiter row included.
        let in_name = value.find("Ada").unwrap();
        let (grown, caret) = apply(value, grow_table(value, in_name, true).unwrap());
        assert_eq!(
            grown,
            "Plan:\n\n| Name |     | Role     |\n| ---- | --- | -------- |\n\
             | Ada  |     | engineer |\n\nThanks"
        );
        let ada = grown.find("| Ada  |").unwrap();
        assert_eq!(caret, ada + "| Ada  | ".len());
        assert!(grow_table("no table here", 3, true).is_none());
    }

    #[test]
    fn a_table_loses_the_caret_s_row_or_column_but_keeps_its_header() {
        let value =
            "Plan:\n\n| Name | Role |\n| --- | --- |\n| Ada | engineer |\n| Bo | ops |\n\nThanks";
        let apply = |value: &str, (range, text, caret): (Range<usize>, String, usize)| {
            let shrunk = format!("{}{}{}", &value[..range.start], text, &value[range.end..]);
            (shrunk, caret)
        };
        // Ada's row goes; the caret lands in the row that took its place.
        let on_ada = value.find("engineer").unwrap();
        let (shrunk, caret) = apply(value, shrink_table(value, on_ada, false).unwrap());
        assert_eq!(
            shrunk,
            "Plan:\n\n| Name | Role |\n| ---- | ---- |\n| Bo   | ops  |\n\nThanks"
        );
        assert_eq!(caret, shrunk.find("ops").unwrap());
        // The last body row going sends the caret back to the header.
        let on_bo = shrunk.find("Bo").unwrap();
        let (header_only, caret) = apply(&shrunk, shrink_table(&shrunk, on_bo, false).unwrap());
        assert_eq!(
            header_only,
            "Plan:\n\n| Name | Role |\n| ---- | ---- |\n\nThanks"
        );
        assert_eq!(caret, header_only.find("Name").unwrap());
        // The header and delimiter rows stay.
        assert!(shrink_table(value, value.find("Name").unwrap(), false).is_none());
        assert!(shrink_table(value, value.find("---").unwrap(), false).is_none());
        // The Role column goes from every row, the delimiter row included.
        let (shrunk, caret) = apply(value, shrink_table(value, on_ada, true).unwrap());
        assert_eq!(
            shrunk,
            "Plan:\n\n| Name |\n| ---- |\n| Ada  |\n| Bo   |\n\nThanks"
        );
        assert_eq!(caret, shrunk.find("Ada").unwrap());
        // A table's only column stays, and prose isn't a table.
        let on_name = shrunk.find("Name").unwrap();
        assert!(shrink_table(&shrunk, on_name, true).is_none());
        assert!(shrink_table("no table here", 3, true).is_none());
    }

    #[test]
    fn a_numbered_list_counts_up_again_by_level_from_its_first_number() {
        let apply = |value: &str, caret: usize| {
            let (range, text, caret) = renumber_list(value, caret).unwrap();
            let done = format!("{}{}{}", &value[..range.start], text, &value[range.end..]);
            (done, caret)
        };
        let value = "Steps:\n1. pack\n2. drive\n2. park\n  1. left lot\n  5. right lot\n    more words\n5. walk\n\n1. after";
        let at = value.find("park").unwrap();
        let (done, caret) = apply(value, at);
        assert_eq!(
            done,
            "Steps:\n1. pack\n2. drive\n3. park\n  1. left lot\n  2. right lot\n    more words\n4. walk\n\n1. after"
        );
        assert_eq!(caret, done.find("park").unwrap());
        // A list that starts at 3 keeps doing so; one past 9 moves the caret.
        let value = "3) a\n3) b\n3) c\n3) d\n3) e\n3) f\n3) g\n3) h";
        let at = value.rfind('h').unwrap();
        let (done, caret) = apply(value, at);
        assert_eq!(done, "3) a\n4) b\n5) c\n6) d\n7) e\n8) f\n9) g\n10) h");
        assert_eq!(caret, done.rfind('h').unwrap());
        // In step already, not a numbered line, or in code: nothing to do.
        assert_eq!(renumber_list("1. a\n2. b", 3), None);
        assert_eq!(renumber_list("- a\n- a", 3), None);
        assert_eq!(renumber_list("```\n1. a\n1. b\n```", 6), None);
    }

    #[test]
    fn tidy_table_adds_a_missing_delimiter_and_pads_short_rows() {
        let value = "| a | b | c |\n| 1 |";
        let (_, text, _) = tidy_table(value, 1).unwrap();
        assert_eq!(
            text,
            "| a   | b   | c   |\n| --- | --- | --- |\n| 1   |     |     |"
        );
        // Past a row's last pipe the caret stays at the end of that row.
        let value = "|a|b|\n|-|-|\n|1|2|";
        let (_, text, after) = tidy_table(value, 5).unwrap();
        assert_eq!(after, "| a   | b   |".len());
        assert!(text.starts_with("| a   | b   |\n"));
        assert_eq!(tidy_table("no table here", 3), None);
        assert_eq!(tidy_table("```\n| a |\n| b |\n```", 6), None);
    }

    #[test]
    fn checklist_marks_lines_and_turns_bullets_into_tasks() {
        assert_eq!(
            apply("milk\n- eggs", 0..10, LineFormat::Tasks),
            "- [ ] milk\n- [ ] eggs"
        );
        assert_eq!(
            apply("- [ ] milk\n- [x] eggs", 0..20, LineFormat::Tasks),
            "milk\neggs"
        );
    }

    #[test]
    fn a_table_goes_on_lines_of_its_own_with_its_first_cell_chosen() {
        let (text, cell) = table_at("See:", 4, "Column");
        assert_eq!(text, "\n\n| Column | Column |\n| --- | --- |\n|  |  |");
        assert_eq!(&text[cell], "Column");
        let (text, _) = table_at("a\nb", 2, "Column");
        assert_eq!(text, "\n| Column | Column |\n| --- | --- |\n|  |  |\n\n");
    }

    #[test]
    fn tab_walks_table_cells_and_adds_a_row_at_the_end() {
        let table = "| Task | Who |\n| --- | --- |\n| ship | ada |";
        let tab = |at: usize, back: bool| table_tab(table, &(at..at), back);
        // Task -> Who, skipping nothing; Who -> ship, past the delimiter row.
        assert_eq!(tab(3, false), Some((None, 9..12)));
        assert_eq!(tab(10, false), Some((None, 31..35)));
        assert_eq!(tab(33, true), Some((None, 9..12)));
        // Going back from the first cell leaves Shift+Tab to the composer.
        assert_eq!(tab(3, true), None);
        // The last cell adds an empty row and goes to its first cell.
        assert_eq!(
            tab(40, false),
            Some((
                Some((table.len(), "\n|  |  |".to_string())),
                table.len() + 3..table.len() + 3
            ))
        );
        // Just past the closing pipe, where typing a row ends, is the last cell.
        assert_eq!(tab(table.len(), false), tab(40, false));
        // Not in a table: a lone pipe line or prose.
        assert_eq!(table_tab("| a |", &(2..2), false), None);
        assert_eq!(table_tab("hello", &(2..2), false), None);
    }

    #[test]
    fn a_pasted_quote_sits_on_lines_of_its_own() {
        assert_eq!(
            quoted_paste("", 0..0, "one\r\n\ntwo\n"),
            "> one\n>\n> two\n\n"
        );
        assert_eq!(quoted_paste("As you said", 11..11, "ok"), "\n> ok\n\n");
        assert_eq!(quoted_paste("Hi\n\nthen", 3..3, "ok"), "> ok\n");
        assert_eq!(quoted_paste("Hi\nthen", 3..3, "ok"), "> ok\n\n");
    }

    #[test]
    fn a_newline_under_an_opening_fence_closes_it() {
        let closes = |fence: &str| Some(fence.to_owned());
        assert_eq!(close_fence("```\n", 4), closes("\n```"));
        assert_eq!(close_fence("Look:\n```rust\n", 14), closes("\n```"));
        // A long fence closes with one as long, and shorter fences below
        // close nothing.
        assert_eq!(close_fence("````md\n", 7), closes("\n````"));
        assert_eq!(close_fence("````\n\n```\nx\n```", 5), closes("\n````"));
        assert_eq!(close_fence("````\n\nx\n````", 5), None);
        // A closing fence, one already closed below, or a fence in a line.
        assert_eq!(close_fence("```\nx\n```\n", 10), None);
        assert_eq!(close_fence("```\n\nx\n```", 4), None);
        assert_eq!(close_fence("```js run\n", 10), None);
        assert_eq!(close_fence("a ```\n", 6), None);
        assert_eq!(close_fence("```\nlet x", 4), None);
    }

    #[test]
    fn a_code_block_fences_sit_on_lines_of_their_own() {
        let fence = |value: &str, selection: Range<usize>| {
            let (before, after) = fence_for(value, selection.clone());
            format!(
                "{}{before}{}{after}{}",
                &value[..selection.start],
                &value[selection.clone()],
                &value[selection.end..]
            )
        };
        assert_eq!(fence("let x = 1;", 0..10), "```\nlet x = 1;\n```");
        assert_eq!(
            fence("Try let x = 1; now", 4..14),
            "Try \n```\nlet x = 1;\n```\n now"
        );
        assert_eq!(fence("a\nb\nc", 2..3), "a\n```\nb\n```\nc");
        assert_eq!(fence("", 0..0), "```\n\n```");
        assert_eq!(fence("```\nx\n```", 0..9), "````\n```\nx\n```\n````");
        assert_eq!(
            fence("````\n```\nx\n```\n````", 0..19),
            "`````\n````\n```\nx\n```\n````\n`````"
        );
        assert_eq!(fence("x\ny", 0..2), "```\nx\n```\ny");
    }

    #[test]
    fn a_typed_mark_wraps_the_words_not_the_spaces() {
        assert_eq!(super::typed_wrap("~"), Some(("~~", "~~")));
        assert_eq!(super::typed_wrap("("), Some(("(", ")")));
        assert_eq!(super::typed_wrap("\""), None);
        assert_eq!(super::typed_wrap("a"), None);
        let text = "Run cargo test before";
        assert_eq!(super::trimmed(text, 3..14), Some(4..14));
        assert_eq!(super::trimmed(text, 3..4), None);
    }

    #[test]
    fn tab_nests_list_items_and_shift_tab_lifts_them() {
        let tab = |value: &str, selection: std::ops::Range<usize>, outdent: bool| {
            indent_lines(value, selection, outdent).map(|(range, text, after)| {
                let mut value = value.to_string();
                value.replace_range(range, &text);
                (value, after)
            })
        };
        // A bullet nests by two spaces, the caret keeping its place.
        assert_eq!(
            tab("- one\n- two", 9..9, false),
            Some(("- one\n  - two".to_string(), 11..11))
        );
        // A numbered item nests by its marker's width and starts again at 1.
        assert_eq!(
            tab("1. one\n2. two", 10..10, false),
            Some(("1. one\n   1. two".to_string(), 13..13))
        );
        // A task box nests like its bullet.
        assert_eq!(
            tab("- [ ] a\n- [ ] b", 15..15, false).map(|(value, _)| value),
            Some("- [ ] a\n  - [ ] b".to_string())
        );
        // Never deeper than one step under the item above, or Markdown
        // reads a code block; the first item has nothing to nest under.
        assert_eq!(tab("- one\n  - two", 13..13, false), None);
        assert_eq!(tab("- one", 5..5, false), None);
        // Shift+Tab lifts, and every selected line moves.
        assert_eq!(
            tab("  - a\n  - b", 0..11, true),
            Some(("- a\n- b".to_string(), 0..7))
        );
        // Not a list, a top-level item lifted, a quote or code: the key
        // keeps its job.
        assert_eq!(tab("plain text", 3..3, false), None);
        assert_eq!(tab("- top", 3..3, true), None);
        assert_eq!(tab("> quote", 3..3, false), None);
        assert_eq!(tab("```\n- a", 7..7, false), None);
    }

    #[test]
    fn clean_link_drops_only_tracking_keys() {
        use super::clean_link;
        assert_eq!(
            clean_link("https://example.com/a?id=4&utm_source=x&UTM_Medium=y&fbclid=z#top")
                .as_deref(),
            Some("https://example.com/a?id=4#top")
        );
        assert_eq!(
            clean_link(" https://example.com/?utm_campaign=spring ").as_deref(),
            Some("https://example.com/")
        );
        assert_eq!(clean_link("https://example.com/?id=4&q=utm_source"), None);
        assert_eq!(clean_link("https://example.com/#utm_source=x"), None);
        assert_eq!(clean_link("see https://example.com/?utm_source=x"), None);
        assert_eq!(clean_link("ftp://example.com/?utm_source=x"), None);
    }

    use super::*;

    #[test]
    fn spreadsheet_cells_paste_as_a_table() {
        assert_eq!(
            pasted_table("Name\tOwner\nBuild\tAda\nShip | it\tSam\n").as_deref(),
            Some("| Name | Owner |\n| --- | --- |\n| Build | Ada |\n| Ship \\| it | Sam |")
        );
        assert_eq!(
            pasted_table("a\t\tc\r\nd\te\t\r\n").as_deref(),
            Some("| a |  | c |\n| --- | --- | --- |\n| d | e |  |")
        );
    }

    #[test]
    fn code_keeps_pasted_cells_as_they_are() {
        assert!(in_code("```\nfn x", 8));
        assert!(in_code("see `a", 6));
        assert!(!in_code("```\nx\n```\n", 10));
        assert!(!in_code("see `a` and ", 12));
    }

    #[test]
    fn code_pastes_as_a_block_and_prose_does_not() {
        let rust = "fn main() {\n    let x = 1;\n    println!(\"{x}\");\n}\n";
        assert_eq!(
            pasted_code(rust).as_deref(),
            Some("```\nfn main() {\n    let x = 1;\n    println!(\"{x}\");\n}\n```")
        );
        let python = "def area(r):\r\n    import math\r\n    return math.pi * r ** 2\r\n";
        assert!(pasted_code(python).is_some());
        let json = "{\n  \"name\": \"matty\",\n  \"version\": 2\n}";
        assert!(pasted_code(json).is_some());
        // Prose, a list, two lines, a log, and code already fenced.
        assert_eq!(
            pasted_code(
                "Hi all,\nthe build is green again (finally).\nShip it when you are ready to go."
            ),
            None
        );
        assert_eq!(pasted_code("- one();\n- two();\n- three();"), None);
        assert_eq!(pasted_code("let a = 1;\nlet b = 2;"), None);
        assert_eq!(
            pasted_code("12:00 INFO started\n12:01 INFO ready\n12:02 WARN slow"),
            None
        );
        assert_eq!(
            pasted_code("```\nfn a() {}\nfn b() {}\nfn c() {}\n```"),
            None
        );
        // Chat that only looks like code: smileys, an address, brackets,
        // sentences that open with a keyword.
        for chat in [
            "ok :)\nsounds good,\nthanks :)",
            "John Smith,\n12 Main St,\nSpringfield (IL)",
            "Hi team\nthe deploy (v2) is done,\nplease check (thanks)",
            "let me know (a) or (b)\nif so ping me\nfor now I'll wait",
        ] {
            assert_eq!(pasted_code(chat), None, "{chat}");
        }
        // YAML keeps its indentation in a block.
        assert!(pasted_code("server:\n  host: example.com\n  port: 8065\n").is_some());
    }

    #[test]
    fn other_tabbed_text_pastes_as_it_is() {
        // One row, one column, ragged rows, indented code.
        assert_eq!(pasted_table("a\tb"), None);
        assert_eq!(pasted_table("a\nb"), None);
        assert_eq!(pasted_table("a\tb\nc"), None);
        assert_eq!(pasted_table("fn main() {\n\tprintln!();\n}"), None);
        assert_eq!(pasted_table("if x {\n\ty\n\tz\n}"), None);
    }

    fn continued(value: &str) -> Option<String> {
        let (range, text) = continue_list(value, value.len())?;
        let mut out = value.to_string();
        out.replace_range(range, &text);
        Some(out)
    }

    #[test]
    fn a_newline_continues_lists_and_quotes() {
        assert_eq!(continued("- milk\n").as_deref(), Some("- milk\n- "));
        assert_eq!(
            continued("intro\n  * eggs\n").as_deref(),
            Some("intro\n  * eggs\n  * ")
        );
        assert_eq!(continued("9. nine\n").as_deref(), Some("9. nine\n10. "));
        assert_eq!(continued("2) two\n").as_deref(), Some("2) two\n3) "));
        assert_eq!(continued("> said\n").as_deref(), Some("> said\n> "));
        assert_eq!(
            continued("- [x] done\n").as_deref(),
            Some("- [x] done\n- [ ] ")
        );
        assert_eq!(continued("plain\n"), None);
        assert_eq!(continued("-not a list\n"), None);
        assert_eq!(
            continued("2026. was\n").as_deref(),
            Some("2026. was\n2027. ")
        );
        assert_eq!(continued("```\n- code\n"), None);
    }

    #[test]
    fn a_newline_under_an_empty_item_ends_the_list() {
        assert_eq!(continued("- milk\n- \n").as_deref(), Some("- milk\n\n"));
        assert_eq!(continued("1. one\n2. \n").as_deref(), Some("1. one\n\n"));
    }

    #[test]
    fn a_newline_before_an_items_text_keeps_both_items() {
        let value = "- \nmilk";
        let (range, text) = continue_list(value, 3).expect("an edit");
        assert_eq!((range, text.as_str()), (3..3, "- "));
    }

    #[test]
    fn a_newline_in_the_middle_of_an_item_moves_the_rest_to_a_new_one() {
        let value = "- milk\neggs";
        let (range, text) = continue_list(value, 7).expect("an edit");
        assert_eq!((range, text.as_str()), (7..7, "- "));
    }

    fn apply(value: &str, selection: Range<usize>, format: LineFormat) -> String {
        let (range, text, _) = format_lines(value, selection, format);
        format!("{}{text}{}", &value[..range.start], &value[range.end..])
    }

    #[test]
    fn a_link_pasted_over_text_links_it() {
        assert_eq!(
            paste_link("the plan", " https://example.com/plan\n").as_deref(),
            Some("[the plan](https://example.com/plan)")
        );
        assert_eq!(
            paste_link(" is ready ", "https://example.com").as_deref(),
            Some(" [is ready](https://example.com) ")
        );
        // Not an address, nothing selected, several lines, or an address
        // over an address: an ordinary paste.
        assert_eq!(paste_link("the plan", "see the plan"), None);
        assert_eq!(paste_link("the plan", "example.com"), None);
        assert_eq!(paste_link(" ", "https://example.com"), None);
        assert_eq!(paste_link("one\ntwo", "https://example.com"), None);
        assert_eq!(
            paste_link("https://old.example", "https://example.com"),
            None
        );
    }

    #[test]
    fn line_formats_mark_every_selected_line_and_toggle_off() {
        let value = "intro\nfirst\nsecond\noutro";
        // The caret on one line marks only that line.
        assert_eq!(
            apply(value, 7..7, LineFormat::Quote),
            "intro\n> first\nsecond\noutro"
        );
        // A selection across lines marks each of them; numbers count up.
        assert_eq!(
            apply(value, 8..15, LineFormat::Numbers),
            "intro\n1. first\n2. second\noutro"
        );
        assert_eq!(
            apply(value, 8..15, LineFormat::Bullets),
            "intro\n- first\n- second\noutro"
        );
        // Marked already: the same button takes the marks off.
        assert_eq!(apply("- a\n- b", 0..7, LineFormat::Bullets), "a\nb");
        assert_eq!(apply("12. a", 0..0, LineFormat::Numbers), "a");
        // Only some marked: the rest get the mark, none get it twice.
        assert_eq!(apply("- a\nb", 0..5, LineFormat::Bullets), "- a\n- b");
        // An empty composer gets a marker to type after.
        assert_eq!(apply("", 0..0, LineFormat::Quote), "> ");
    }

    #[test]
    fn a_text_style_replaces_any_heading_on_the_lines() {
        let style = |value: &str, selection: Range<usize>, level| {
            let (range, text, _) = heading_lines(value, selection, level);
            format!("{}{text}{}", &value[..range.start], &value[range.end..])
        };
        assert_eq!(style("intro\ntitle", 7..7, 2), "intro\n## title");
        assert_eq!(style("### a\nb", 0..7, 1), "# a\n# b");
        assert_eq!(style("## a\n#tag", 0..9, 0), "a\n#tag");
        assert_eq!(style("", 0..0, 4), "#### ");
    }

    #[test]
    fn the_selection_after_covers_the_new_lines() {
        let (range, text, after) = format_lines("a\nb", 2..3, LineFormat::Quote);
        assert_eq!((range, text.as_str(), after), (2..3, "> b", 2..5));
    }
}
