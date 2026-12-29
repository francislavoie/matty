//! The demo workspace. It is not in the app: the phone gets the one the web
//! demo opens, when someone asks for it.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use matty_store::StoreError;

use crate::account::{STOPPED, run};

/// Where `scripts/web` publishes `crates/matty-web/demo/demo.sqlite`.
const ADDRESS: &str = "https://demo.karyalabs.dev/matty/demo.sqlite.gz";

/// It is 1 MB, and 4 MB unpacked. More than this is something else.
const MAX: u64 = 32 << 20;

const UNREACHABLE: &str = "The demo could not be loaded. Check your connection and try again.";

/// Where it is kept, in the app's folder for what it can load again.
pub fn file(cache: &str) -> PathBuf {
    Path::new(cache).join("demo.sqlite")
}

/// Has the demo ready for `session::open_demo`. With `latest` it is loaded
/// again, and the one from last time is only for a phone that is offline.
pub async fn fetch(cache: &str, latest: bool) -> Result<(), String> {
    let file = file(cache);
    if !latest && is_ready(&file) {
        return Ok(());
    }
    let loaded = run(async move { load(&file).await }).await.ok_or(STOPPED)?;
    match loaded {
        Err(_) if is_ready(&self::file(cache)) => Ok(()),
        loaded => loaded,
    }
}

fn is_ready(file: &Path) -> bool {
    std::fs::read(file).is_ok_and(|snapshot| check(&snapshot).is_ok())
}

async fn load(file: &Path) -> Result<(), String> {
    let packed = matty_api::download(ADDRESS, MAX)
        .await
        .map_err(|_| UNREACHABLE)?;
    let mut snapshot = Vec::new();
    flate2::read::GzDecoder::new(&packed[..])
        .take(MAX)
        .read_to_end(&mut snapshot)
        .map_err(|_| UNREACHABLE)?;
    check(&snapshot)?;
    // Moved into place whole, so that half a file is never opened.
    let part = file.with_extension("part");
    std::fs::write(&part, &snapshot)
        .and_then(|()| std::fs::rename(&part, file))
        .map_err(|error| format!("The demo could not be saved: {error}"))
}

/// Whether this version of the app can open it.
fn check(snapshot: &[u8]) -> Result<(), String> {
    match matty_store::demo::open(snapshot) {
        Ok(Some(_)) => Ok(()),
        Err(StoreError::TooNew { .. }) => Err("Update Matty to try the demo.".to_owned()),
        Ok(None) | Err(_) => Err(UNREACHABLE.to_owned()),
    }
}
