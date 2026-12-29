//! PDF attachments shown inside Matty: a click on a PDF's card opens it over
//! the window, as an image opens in the lightbox, with its pages to scroll
//! through, zoom, search, links to follow, text to copy, and its pages and
//! outline in a list. Blood PDF (`vendor/blood-pdf`) reads and draws the
//! file; the bar and boxes around it are Matty's.
//!
//! Its form fields can be filled in and the result saved as a copy; nothing
//! else in it can be changed, and a form's own scripts don't run.
//!
//! It prints through the system's `lp`, so not on Windows yet.
//!
//! Only the desktops have it (`build.rs` sets `pdf` there). The web and iOS
//! builds open PDFs as they always have.

#[cfg(pdf)]
mod view;
#[cfg(not(pdf))]
#[path = "pdf_viewer/none.rs"]
mod view;

use std::collections::HashSet;

use gpui_kit::{App, SharedString};

pub(crate) use view::{PdfViewer, PdfViewerEvent, dialog};

/// The largest PDF the viewer opens; bigger ones download instead.
pub const MAX_BYTES: u64 = 64 << 20;

/// Whether the viewer opens a file of this name and size in this build.
pub fn opens(name: &str, size: u64) -> bool {
    cfg!(pdf) && is_pdf(name) && size <= MAX_BYTES
}

/// Whether a file, by its name, is a PDF.
pub fn is_pdf(name: &str) -> bool {
    std::path::Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pdf"))
}

/// Files that took longer to open or draw than the viewer waits. A thread
/// can't be stopped, so one may still be busy with such a file: opening it
/// again would only add another, and it downloads instead.
#[derive(Default)]
struct TooSlow(HashSet<SharedString>);

impl gpui_kit::Global for TooSlow {}

pub(crate) fn too_slow(file: &SharedString, cx: &App) -> bool {
    cx.try_global::<TooSlow>()
        .is_some_and(|files| files.0.contains(file))
}

#[cfg_attr(not(pdf), allow(dead_code))]
fn note_too_slow(file: SharedString, cx: &mut App) {
    cx.default_global::<TooSlow>().0.insert(file);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pdfs_are_known_by_their_extension_and_size() {
        assert!(is_pdf("notes.pdf") && is_pdf("Scan 2.PDF"));
        assert!(!is_pdf("notes.pdf.zip") && !is_pdf("pdf"));
        assert_eq!(opens("notes.pdf", MAX_BYTES), cfg!(pdf));
        assert!(!opens("notes.pdf", MAX_BYTES + 1));
    }
}
