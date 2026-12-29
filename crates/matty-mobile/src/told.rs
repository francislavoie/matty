//! What the server's admin tells everyone, until the user closes it.

use std::path::PathBuf;

use matty_api::capabilities::Announcement;

use crate::api::rows::AdminNote;

/// The last one, and whether it was closed.
#[derive(Default)]
pub struct Told {
    last: Option<Announcement>,
    closed: bool,
    /// Where the phone keeps both, so that it is there as soon as the app opens
    /// and one that was closed stays away.
    kept: Option<PathBuf>,
}

impl Told {
    pub fn kept_at(kept: Option<PathBuf>) -> Self {
        let last = kept.as_ref().and_then(|path| std::fs::read(path).ok());
        let last = last.and_then(|text| serde_json::from_slice(&text).ok());
        let (last, closed) = last.unwrap_or_default();
        Self { last, closed, kept }
    }

    /// Takes in what the server says now. Other words show again.
    pub fn know(&mut self, told: Option<Announcement>) {
        if self.last != told {
            self.last = told;
            self.closed = false;
            self.keep();
        }
    }

    pub fn close(&mut self) {
        self.closed = true;
        self.keep();
    }

    pub fn shown(&self) -> Option<AdminNote> {
        let last = self.last.as_ref()?;
        (!self.closed || !last.dismissible).then(|| crate::session::announcement(last))
    }

    fn keep(&self) {
        if let Some(path) = &self.kept
            && let Ok(text) = serde_json::to_vec(&(&self.last, self.closed))
        {
            let _ = path.parent().map(std::fs::create_dir_all);
            let _ = std::fs::write(path, text);
        }
    }
}
