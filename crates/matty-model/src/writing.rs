//! Markdown as the user writes it: formats put on and taken off a selection,
//! and lists that go on with the next line.

use std::ops::Range;

/// What a bulleted item starts with.
pub const BULLETS: [&str; 3] = ["- ", "* ", "+ "];

/// The length of a `12. ` or `3) ` mark at the start of `line`.
pub fn numbered_mark(line: &str) -> Option<usize> {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    let rest = line.get(digits..)?;
    (digits > 0 && (rest.starts_with(". ") || rest.starts_with(") "))).then_some(digits + 2)
}

/// A block format that starts each line: a quote or a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineFormat {
    /// `> `.
    Quote,
    /// `- `.
    Bullets,
    /// `1. `, counting up.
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
            // An empty line of a quote has the sign alone.
            Self::Quote if line == ">" => Some(1),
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
pub fn format_lines(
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

/// After a newline typed at `cursor` in `value`, the edit that continues
/// the list or quote on the line above, as Slack, Discord and GitHub do:
/// the next item's marker, or, under an item left empty, that marker taken
/// away to end the list. The range to replace and its text. Lines in a code
/// block are left as typed.
pub fn continue_list(value: &str, cursor: usize) -> Option<(Range<usize>, String)> {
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

/// What a list item or a quote starts with.
pub enum Marker<'a> {
    /// The number of an item and what ends it, `.` or `)`.
    Number(u64, char),
    /// Repeats as it is: a bullet, a task box (left unticked) or a quote.
    Fixed(&'a str),
}

/// The list or quote marker `line` starts with, and the text after it.
pub fn list_marker(line: &str) -> Option<(Marker<'_>, &str)> {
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
    let mark = numbered_mark(line)?;
    let digits = mark - 2;
    if digits > 9 {
        return None;
    }
    let number = line[..digits].parse().ok()?;
    let delimiter = char::from(line.as_bytes()[digits]);
    Some((Marker::Number(number, delimiter), &line[mark..]))
}

/// The next task's marker after a task under `bullet`: always unticked.
pub fn task_marker(bullet: &str) -> &'static str {
    match bullet {
        "* " => "* [ ] ",
        "+ " => "+ [ ] ",
        _ => "- [ ] ",
    }
}

/// The whole lines `selection` touches in `value`: their range.
pub fn line_range(value: &str, selection: &Range<usize>) -> Range<usize> {
    let start = value[..selection.start.min(value.len())]
        .rfind('\n')
        .map_or(0, |at| at + 1);
    let end = value[selection.end.min(value.len())..]
        .find('\n')
        .map_or(value.len(), |at| selection.end + at);
    start..end
}

/// `selection` in `value` wrapped in `mark`, or out of it when it already is:
/// the new text and the selection after.
pub fn toggle_mark(value: &str, selection: Range<usize>, mark: &str) -> (String, Range<usize>) {
    if let Some((wrapped, after)) = unwrap_selection(value, selection.clone(), mark, mark) {
        let inside = &value[wrapped.start + mark.len()..wrapped.end - mark.len()];
        let text = format!(
            "{}{inside}{}",
            &value[..wrapped.start],
            &value[wrapped.end..]
        );
        return (text, after);
    }
    let Range { start, end } = selection;
    let text = format!(
        "{}{mark}{}{mark}{}",
        &value[..start],
        &value[start..end],
        &value[end..]
    );
    (text, start + mark.len()..end + mark.len())
}

/// When `selection` in `value` is already wrapped in `before` and `after`,
/// either just outside it or as its own ends: the wrapped range to replace
/// with its inside, and the selection after, so the shortcut toggles the
/// format off (#115). A one-character marker next to another of its kind
/// is part of a longer one, such as `` ` `` in a code fence, and stays.
pub fn unwrap_selection(
    value: &str,
    selection: Range<usize>,
    before: &str,
    after: &str,
) -> Option<(Range<usize>, Range<usize>)> {
    let lone = |at: usize, marker: &str| {
        marker.chars().count() > 1
            || (!value[..at].ends_with(marker) && !value[at + marker.len()..].starts_with(marker))
    };
    // Markers just outside the selection: **|bold|**
    if let (Some(start), Some(end)) = (
        selection.start.checked_sub(before.len()),
        selection.end.checked_add(after.len()),
    ) && value.get(start..selection.start) == Some(before)
        && value.get(selection.end..end) == Some(after)
        && lone(start, before)
        && lone(selection.end, after)
    {
        return Some((start..end, start..selection.end - before.len()));
    }
    // The selection takes the markers in: |**bold**|
    let selected = value.get(selection.clone())?;
    if selected.len() >= before.len() + after.len()
        && selected.starts_with(before)
        && selected.ends_with(after)
    {
        let inner = selected.len() - before.len() - after.len();
        return Some((selection.clone(), selection.start..selection.start + inner));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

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
        // A quote's empty line is marked with the sign alone.
        assert_eq!(apply("> a\n>\n> b", 0..9, LineFormat::Quote), "a\n\nb");
        // An empty composer gets a marker to type after.
        assert_eq!(apply("", 0..0, LineFormat::Quote), "> ");
    }

    #[test]
    fn the_selection_after_covers_the_new_lines() {
        let (range, text, after) = format_lines("a\nb", 2..3, LineFormat::Quote);
        assert_eq!((range, text.as_str(), after), (2..3, "> b", 2..5));
    }

    #[test]
    fn a_format_shortcut_on_formatted_text_takes_the_format_off() {
        // Markers just outside the selection.
        assert_eq!(
            unwrap_selection("a **bold** b", 4..8, "**", "**"),
            Some((2..10, 2..6))
        );
        // Markers inside it.
        assert_eq!(
            unwrap_selection("a **bold** b", 2..10, "**", "**"),
            Some((2..10, 2..6))
        );
        assert_eq!(
            unwrap_selection("a `x` b", 3..4, "`", "`"),
            Some((2..5, 2..3))
        );
        // Not wrapped, or a lone marker that belongs to a longer one.
        assert_eq!(unwrap_selection("a bold b", 2..6, "**", "**"), None);
        assert_eq!(unwrap_selection("``x``", 2..3, "`", "`"), None);
        // A second Cmd+B on an empty pair takes it back out.
        assert_eq!(
            unwrap_selection("****", 2..2, "**", "**"),
            Some((0..4, 0..0))
        );
        assert_eq!(unwrap_selection("**", 0..2, "**", "**"), None);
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
    fn a_mark_goes_on_and_comes_off_again() {
        let (text, selection) = toggle_mark("a bold b", 2..6, "**");
        assert_eq!((text.as_str(), selection.clone()), ("a **bold** b", 4..8));
        assert_eq!(
            toggle_mark(&text, selection, "**"),
            ("a bold b".into(), 2..6)
        );
        assert_eq!(toggle_mark("", 0..0, "`"), ("``".into(), 1..1));
    }
}
