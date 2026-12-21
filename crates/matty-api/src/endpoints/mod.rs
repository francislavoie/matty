//! Typed endpoint wrappers, grouped by area.

/// Writes a [`Client`](crate::Client) method for each endpoint whose call is
/// one request: `name(arguments) -> Answer = verb("path/{argument}", rest);`,
/// where `verb` is the `Client` method that sends it, and the path takes the
/// arguments by name.
macro_rules! endpoints {
    ($($(#[$doc:meta])* $name:ident($($arg:ident: $ty:ty),*) -> $answer:ty
        = $verb:ident($path:literal $(, $rest:expr)*);)*) => {
        impl crate::Client {
            $($(#[$doc])*
            pub async fn $name(&self, $($arg: $ty),*) -> crate::Result<$answer> {
                self.$verb(&format!($path) $(, $rest)*).await
            })*
        }
    };
}

pub(crate) mod apps;
mod bookmarks;
pub(crate) mod browse;
mod calls;
mod commands;
pub(crate) mod files;
mod initial_load;
pub(crate) mod posts;
pub(crate) mod push;
pub(crate) mod system;
pub(crate) mod teams;
pub(crate) mod users;

/// The query for one page of a list, counted from 0.
pub(crate) fn paged(page: impl ToString, per_page: impl ToString) -> [(&'static str, String); 2] {
    [
        ("page", page.to_string()),
        ("per_page", per_page.to_string()),
    ]
}
