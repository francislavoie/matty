//! Markdown put on what the user is writing.

use std::ops::Range;

use flutter_rust_bridge::frb;
use matty_model::writing::{LineFormat, format_lines, toggle_mark};

/// A format for what is selected.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextFormat {
    /// `**bold**`.
    Bold,
    /// `_italic_`.
    Italic,
    /// `~~strikethrough~~`.
    Strikethrough,
    /// Code, in a block of its own when it has several lines.
    Code,
    /// Each line quoted.
    Quote,
    /// Each line an item with a bullet.
    Bullets,
    /// Each line a numbered item.
    Numbers,
}

/// What is written, around what is selected in it.
#[derive(Clone, Debug)]
pub struct Selected {
    /// What comes before.
    pub before: String,
    /// What is selected.
    pub selected: String,
    /// What comes after.
    pub after: String,
}

/// Puts `format` on what is selected, or takes it off when it has it.
#[frb(sync)]
pub fn format_text(text: Selected, format: TextFormat) -> Selected {
    let Selected {
        before,
        selected,
        after,
    } = text;
    let value = format!("{before}{selected}{after}");
    let selection = before.len()..before.len() + selected.len();
    let lines = |format| {
        let (range, text, selection) = format_lines(&value, selection.clone(), format);
        let value = format!("{}{text}{}", &value[..range.start], &value[range.end..]);
        (value, selection)
    };
    let (value, Range { start, end }) = match format {
        TextFormat::Bold => toggle_mark(&value, selection, "**"),
        TextFormat::Italic => toggle_mark(&value, selection, "_"),
        TextFormat::Strikethrough => toggle_mark(&value, selection, "~~"),
        TextFormat::Code if selected.contains('\n') => code_block(&before, &selected, &after),
        TextFormat::Code => toggle_mark(&value, selection, "`"),
        TextFormat::Quote => lines(LineFormat::Quote),
        TextFormat::Bullets => lines(LineFormat::Bullets),
        TextFormat::Numbers => lines(LineFormat::Numbers),
    };
    Selected {
        before: value[..start].to_owned(),
        selected: value[start..end].to_owned(),
        after: value[end..].to_owned(),
    }
}

/// `selected` between fences, each on a line of its own.
fn code_block(before: &str, selected: &str, after: &str) -> (String, Range<usize>) {
    let open = match before {
        "" => "```\n",
        _ if before.ends_with('\n') => "```\n",
        _ => "\n```\n",
    };
    let close = match after {
        "" => "\n```",
        _ if after.starts_with('\n') => "\n```",
        _ => "\n```\n",
    };
    let start = before.len() + open.len();
    (
        format!("{before}{open}{selected}{close}{after}"),
        start..start + selected.len(),
    )
}
