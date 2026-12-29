//! Code in a message or a file, in colors.

/// What a piece of code is, for its color.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeLook {
    /// Nothing that has a color.
    Plain,
    /// A comment.
    Comment,
    /// A word of the language itself.
    Keyword,
    /// Text in quotes.
    Text,
    /// A number or another value written out.
    Value,
    /// The name of a function.
    Function,
    /// The name of a type.
    Type,
    /// A tag or a key, and what a diff adds.
    Tag,
}

/// A run of code that looks the same.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodePiece {
    /// As written.
    pub text: String,
    /// What it is.
    pub look: CodeLook,
}

/// `code` in pieces to color. None when nobody knows its `language`: what
/// follows the three backticks, or a file's extension.
pub async fn color_code(language: String, code: String) -> Option<Vec<CodePiece>> {
    crate::code::pieces(&language, &code)
}
