//! Which files can go with a message.

use flutter_rust_bridge::frb;
use matty_model::file_text;

use crate::api::rows::RichBlock;
use crate::session::session;
use crate::text;

/// A file on the phone that is to go with a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewFile {
    /// Its name.
    pub name: String,
    /// How many bytes it has.
    pub size: i64,
}

/// The most that goes with one message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileLimits {
    /// How many files.
    pub count: i32,
    /// How many bytes each can have.
    pub size: i64,
}

/// What came of adding files to a message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Admitted {
    /// Whether each one goes, in their order.
    pub taken: Vec<bool>,
    /// Why the others do not.
    pub note: Option<String>,
}

/// What the server takes, or Mattermost's own limits until it says.
#[frb(sync)]
pub fn file_limits() -> FileLimits {
    session().file_limits()
}

/// Which files can go with a message that has `held` files already.
#[frb(sync)]
pub fn admit_files(files: Vec<NewFile>, held: i32) -> Admitted {
    session().admit_files(&files, held)
}

/// A text or code file, to read here.
#[derive(Clone, Debug, PartialEq)]
pub struct TextFile {
    /// The file as it is, or its start.
    pub source: String,
    /// Whether its lines are prose, which may break anywhere.
    pub prose: bool,
    /// Why that is not all of it.
    pub source_note: Option<String>,
    /// What it stands for: a table, laid out JSON or formatted text. Empty
    /// when it is only what it is.
    pub shown: Vec<RichBlock>,
    /// Why that is not all of it.
    pub shown_note: Option<String>,
}

/// Whether a file of that name is one to read here.
#[frb(sync)]
pub fn is_text_file(name: String) -> bool {
    file_text::language(name.as_ref()).is_some()
}

/// Reads a file the phone has. None for one that another app shows better.
pub async fn read_text_file(path: String, name: String) -> Option<TextFile> {
    let language = file_text::language(name.as_ref())?;
    let about = std::fs::metadata(&path).ok()?;
    if about.len() > file_text::MAX_BYTES {
        return None;
    }
    let text = String::from_utf8(std::fs::read(&path).ok()?).ok()?;
    Some(text_file(&text, &name, language))
}

fn text_file(text: &str, name: &str, language: &str) -> TextFile {
    let first_lines = |text: &str| {
        let mut lines = text.lines();
        let some: Vec<&str> = lines.by_ref().take(file_text::MAX_LINES).collect();
        let note = lines
            .next()
            .map(|_| format!("Only the first {} lines.", file_text::MAX_LINES));
        (some.join("\n"), note)
    };
    let (source, source_note) = first_lines(text);
    let table = file_text::table_delimiter(name.as_ref())
        .and_then(|delimiter| file_text::table(text, delimiter));
    let (shown, shown_note) = match (table, language) {
        (Some(table), _) => {
            let (rows, columns) = (table.rows, file_text::MAX_COLUMNS);
            let note = match (table.rows_cut, table.columns_cut) {
                (true, true) => Some(format!("Only the first {rows} rows and {columns} columns.")),
                (true, false) => Some(format!("Only the first {rows} rows.")),
                (false, true) => Some(format!("Only the first {columns} columns.")),
                (false, false) => None,
            };
            (text::document(&table.markdown), note)
        }
        // JSON cut short is not JSON.
        (None, "json") if source_note.is_none() => match file_text::pretty_json(text) {
            Some(pretty) => {
                let (code, note) = first_lines(&pretty);
                let language = language.to_owned();
                (vec![RichBlock::Code { language, code }], note)
            }
            None => (Vec::new(), None),
        },
        (None, "markdown") => (text::document(&source), source_note.clone()),
        _ => (Vec::new(), None),
    };
    TextFile {
        source,
        prose: matches!(language, "" | "markdown"),
        source_note,
        shown,
        shown_note,
    }
}

/// What a file called `old` becomes when the user types `typed`. It keeps its
/// ending. None when that changes nothing.
#[frb(sync)]
pub fn renamed_file(old: String, typed: String) -> Option<String> {
    file_text::renamed(&old, &typed)
}
