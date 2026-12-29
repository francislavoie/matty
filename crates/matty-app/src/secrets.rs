//! The session token and the server's authentication secret, kept in the system's credential store: the macOS
//! Keychain, the Windows Credential Manager, or the Secret Service on Linux
//! (PLAN §6.6). Nothing under Matty's data folder holds it.
//!
//! The store can be missing, as on a Linux desktop without a Secret
//! Service; then Matty signs in each launch, as before. On the web the
//! token is kept in the page's `localStorage`.
//!
//! The store can also be slow, without a limit: a keyring still locked after
//! an automatic login asks for its password first, and a broken service
//! never answers. So a thread of its own talks to it, one request after the
//! other, and the window waits for an answer only as long as [`QUICK`].
//!
//! Builds with the `bench-session-file` feature (never a release) keep it
//! in the file `MATTY_BENCH_SESSION_FILE` names instead: bench/README.md.

use crate::settings::SavedAccount;
#[cfg(target_os = "linux")]
use keyring_core as keyring;
use matty_api::Client;
#[cfg(not(target_family = "wasm"))]
use std::sync::{
    Arc, OnceLock,
    atomic::{AtomicBool, Ordering},
};
#[cfg(not(target_family = "wasm"))]
use std::time::Duration;

/// The credential store's service name for Matty's items.
const SERVICE: &str = "Matty";

/// How long the window waits for the store. An unlocked one answers in a few
/// milliseconds, and its token then connects before the first frame.
#[cfg(not(target_family = "wasm"))]
const QUICK: Duration = Duration::from_millis(150);

/// What an account connects with. Has no `Debug`, so it can't be logged.
#[derive(Clone)]
pub struct Session {
    pub token: String,
    /// What a proxy in front of the server asks for before it lets anything
    /// through; most servers have none.
    pub preauth: Option<String>,
}

impl Session {
    /// `client`, signed in.
    pub fn sign_in(self, client: &Client) -> Client {
        with_preauth(client, self.preauth.as_deref()).with_token(self.token)
    }
}

/// `client`, sending the authentication secret `secret`. A browser can't
/// put it on the WebSocket, so the web app has no use for it.
pub fn with_preauth(client: &Client, secret: Option<&str>) -> Client {
    #[cfg(not(target_family = "wasm"))]
    if let Some(secret) = secret {
        return client.with_preauth_secret(secret);
    }
    #[cfg(target_family = "wasm")]
    let _ = secret;
    client.clone()
}

/// What the store says of an account's session, or its secret alone.
pub enum Saved<T = Session> {
    /// What it holds, or `None` for nothing.
    Now(Option<T>),
    /// The store is still busy, perhaps asking the user to unlock it.
    #[cfg_attr(target_family = "wasm", allow(dead_code))]
    Later(async_channel::Receiver<Option<T>>),
}

impl<T> Saved<T> {
    /// What it holds, however long the store takes.
    pub async fn wait(self) -> Option<T> {
        match self {
            Self::Now(held) => held,
            Self::Later(answer) => answer.recv().await.ok().flatten(),
        }
    }
}

/// The thread that talks to the store, in the order it was asked, so a
/// token saved after a delete stays.
#[cfg(not(target_family = "wasm"))]
struct Asker {
    jobs: std::sync::mpsc::Sender<Box<dyn FnOnce() + Send>>,
    /// The store kept someone waiting and has not answered since: nobody
    /// else waits for it.
    stuck: Arc<AtomicBool>,
}

#[cfg(not(target_family = "wasm"))]
impl Asker {
    fn start() -> Option<Self> {
        let (jobs, asked) = std::sync::mpsc::channel::<Box<dyn FnOnce() + Send>>();
        let stuck = Arc::new(AtomicBool::new(false));
        std::thread::Builder::new()
            .name("matty-secrets".into())
            .spawn({
                let stuck = stuck.clone();
                move || {
                    for job in asked {
                        job();
                        stuck.store(false, Ordering::Relaxed);
                    }
                }
            })
            .inspect_err(|error| tracing::error!(%error, "could not start the secrets thread"))
            .ok()?;
        Some(Self { jobs, stuck })
    }

    /// Runs `job` after those before it. Its answer, if it comes within
    /// `quick`, or where it will arrive.
    fn ask<R: Clone + Send + 'static>(
        &self,
        quick: Duration,
        job: impl FnOnce() -> R + Send + 'static,
    ) -> Result<R, async_channel::Receiver<R>> {
        let (now, soon) = std::sync::mpsc::channel();
        let (later, answer) = async_channel::bounded(1);
        let job = Box::new(move || {
            let result = job();
            let _ = later.try_send(result.clone());
            let _ = now.send(result);
        });
        if self.jobs.send(job).is_err() {
            return Err(answer);
        }
        if self.stuck.load(Ordering::Relaxed) {
            return soon.try_recv().map_err(|_| answer);
        }
        soon.recv_timeout(quick).map_err(|_| {
            self.stuck.store(true, Ordering::Relaxed);
            answer
        })
    }
}

/// [`Asker::ask`] of the app's one thread.
#[cfg(not(target_family = "wasm"))]
fn ask<R: Clone + Send + 'static>(
    job: impl FnOnce() -> R + Send + 'static,
) -> Result<R, async_channel::Receiver<R>> {
    static ASKER: OnceLock<Option<Asker>> = OnceLock::new();
    match ASKER.get_or_init(Asker::start) {
        Some(asker) => asker.ask(QUICK, job),
        None => Ok(job()),
    }
}

/// Keeps `session` for `account`, replacing any older one.
#[cfg(not(target_family = "wasm"))]
pub fn save(account: &SavedAccount, session: Session) {
    save_preauth(account, session.preauth.as_deref().unwrap_or_default());
    let key = account.keychain_key();
    let _ = ask(move || save_now(&key, &session.token));
}

/// The session saved for `account`, if there is one.
#[cfg(not(target_family = "wasm"))]
pub fn load(account: &SavedAccount) -> Saved {
    let (key, preauth) = (account.keychain_key(), preauth_key(account));
    match ask(move || {
        load_now(&key).map(|token| Session {
            token,
            preauth: load_now(&preauth),
        })
    }) {
        Ok(session) => Saved::Now(session),
        Err(answer) => Saved::Later(answer),
    }
}

/// Forgets `account`'s token when it expired. The authentication secret
/// stays, as signing in again needs it.
#[cfg(not(target_family = "wasm"))]
pub fn delete(account: &SavedAccount) {
    let key = account.keychain_key();
    let _ = ask(move || delete_now(&key));
}

/// Forgets everything kept for `account`, on sign-out.
#[cfg(not(target_family = "wasm"))]
pub fn forget(account: &SavedAccount) {
    delete(account);
    save_preauth(account, "");
}

/// Keeps `secret` as the authentication secret of `account`'s server, or
/// none if it is empty.
#[cfg(not(target_family = "wasm"))]
pub fn save_preauth(account: &SavedAccount, secret: &str) {
    let (key, secret) = (preauth_key(account), secret.to_owned());
    let _ = ask(move || {
        if secret.is_empty() {
            delete_now(&key);
        } else {
            save_now(&key, &secret);
        }
    });
}

/// The authentication secret saved for `account`'s server.
#[cfg(not(target_family = "wasm"))]
pub fn load_preauth(account: &SavedAccount) -> Saved<String> {
    let key = preauth_key(account);
    match ask(move || load_now(&key)) {
        Ok(secret) => Saved::Now(secret),
        Err(answer) => Saved::Later(answer),
    }
}

/// The name of the secret's item, next to the token's.
#[cfg(not(target_family = "wasm"))]
fn preauth_key(account: &SavedAccount) -> String {
    format!("{} authentication secret", account.keychain_key())
}

/// One item per server and user, and one for its authentication secret.
#[cfg(not(target_family = "wasm"))]
fn entry(key: &str) -> Option<keyring::Entry> {
    #[cfg(target_os = "linux")]
    if let Err(error) = secret_service() {
        tracing::info!(%error, "no credential store");
        return None;
    }
    keyring::Entry::new(SERVICE, key)
        .inspect_err(|error| tracing::info!(%error, "no credential store"))
        .ok()
}

/// Connects to the Secret Service on the first call that gets there, and
/// keeps that connection. One that fails, as when Matty starts with the
/// session before the service does, is tried again on the next call.
#[cfg(target_os = "linux")]
fn secret_service() -> keyring::Result<()> {
    static CONNECTED: std::sync::Mutex<bool> = std::sync::Mutex::new(false);
    let mut connected = CONNECTED.lock().unwrap_or_else(|error| error.into_inner());
    if !*connected {
        let store = zbus_secret_service_keyring_store::Store::new()?;
        keyring::set_default_store(store);
        *connected = true;
    }
    Ok(())
}

#[cfg(not(target_family = "wasm"))]
fn save_now(key: &str, secret: &str) {
    #[cfg(feature = "bench-session-file")]
    if let Some(file) = bench_file::path() {
        return bench_file::set(&file, key, Some(secret));
    }
    if let Some(entry) = entry(key)
        && let Err(error) = entry.set_password(secret)
    {
        tracing::warn!(%error, "could not save the session");
    }
}

#[cfg(not(target_family = "wasm"))]
fn load_now(key: &str) -> Option<String> {
    #[cfg(feature = "bench-session-file")]
    if let Some(file) = bench_file::path() {
        return bench_file::read(&file)
            .remove(key)
            .filter(|token| !token.is_empty());
    }
    match entry(key)?.get_password() {
        Ok(token) if !token.is_empty() => Some(token),
        Ok(_) | Err(keyring::Error::NoEntry) => None,
        Err(error) => {
            tracing::warn!(%error, "could not read the saved session");
            None
        }
    }
}

#[cfg(not(target_family = "wasm"))]
fn delete_now(key: &str) {
    #[cfg(feature = "bench-session-file")]
    if let Some(file) = bench_file::path() {
        return bench_file::set(&file, key, None);
    }
    match entry(key).map(|entry| entry.delete_credential()) {
        None | Some(Ok(()) | Err(keyring::Error::NoEntry)) => {}
        Some(Err(error)) => tracing::warn!(%error, "could not remove the saved session"),
    }
}

/// The benchmark's stand-in for the credential store. A build made on the
/// spot is signed ad hoc, so each one is a stranger to the keychain item the
/// last one wrote, and macOS stops the run to ask for a password.
#[cfg(all(feature = "bench-session-file", not(target_family = "wasm")))]
mod bench_file {
    use std::collections::BTreeMap;
    use std::path::{Path, PathBuf};

    pub fn path() -> Option<PathBuf> {
        std::env::var_os("MATTY_BENCH_SESSION_FILE")
            .filter(|path| !path.is_empty())
            .map(PathBuf::from)
    }

    pub fn read(file: &Path) -> BTreeMap<String, String> {
        std::fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    pub fn set(file: &Path, key: &str, token: Option<&str>) {
        let mut tokens = read(file);
        match token {
            Some(token) => tokens.insert(key.to_owned(), token.to_owned()),
            None => tokens.remove(key),
        };
        let written = serde_json::to_vec(&tokens)
            .map_err(std::io::Error::other)
            .and_then(|bytes| std::fs::write(file, bytes));
        if let Err(error) = written {
            tracing::warn!(%error, "could not write the bench session file");
        }
    }
}

/// The `localStorage` key for `account`'s token on the web.
#[cfg(target_family = "wasm")]
fn key(account: &SavedAccount) -> String {
    format!("{SERVICE} session {}", account.keychain_key())
}

/// Keeps `session` for `account`. The browser has no credential store, so on
/// the web it goes in this origin's `localStorage`.
#[cfg(target_family = "wasm")]
pub fn save(account: &SavedAccount, session: Session) {
    if let Err(error) = crate::web_storage::set(&key(account), &session.token) {
        tracing::warn!(%error, "could not save the session");
    }
}

/// The token saved for `account`, if there is one.
#[cfg(target_family = "wasm")]
pub fn load(account: &SavedAccount) -> Saved {
    Saved::Now(
        crate::web_storage::get(&key(account))
            .ok()
            .filter(|token| !token.is_empty())
            .map(|token| Session {
                token,
                preauth: None,
            }),
    )
}

/// The web app has no authentication secrets, see [`with_preauth`].
#[cfg(target_family = "wasm")]
pub fn save_preauth(_: &SavedAccount, _: &str) {}

#[cfg(target_family = "wasm")]
pub fn load_preauth(_: &SavedAccount) -> Saved<String> {
    Saved::Now(None)
}

/// Forgets `account`'s token, on sign-out or when it expired.
#[cfg(target_family = "wasm")]
pub fn delete(account: &SavedAccount) {
    let _ = crate::web_storage::remove(&key(account));
}

/// Forgets everything kept for `account`, on sign-out.
#[cfg(target_family = "wasm")]
pub fn forget(account: &SavedAccount) {
    delete(account);
}

#[cfg(all(test, not(target_family = "wasm")))]
mod tests {
    use super::*;

    const LONG: Duration = Duration::from_secs(30);

    #[test]
    fn a_store_that_waits_holds_up_nobody_and_keeps_the_order() {
        let asker = Asker::start().unwrap();
        assert_eq!(asker.ask(LONG, || 1).unwrap(), 1);

        let (unlock, locked) = std::sync::mpsc::channel::<()>();
        let first = asker.ask(Duration::ZERO, move || {
            locked.recv().unwrap();
            2
        });
        // With one request stuck, the next one doesn't wait at all.
        let asked = std::time::Instant::now();
        let second = asker.ask(LONG, || 3);
        assert!(asked.elapsed() < LONG);

        unlock.send(()).unwrap();
        assert_eq!(first.unwrap_err().recv_blocking(), Ok(2));
        assert_eq!(second.unwrap_err().recv_blocking(), Ok(3));
        // Unlocked, it is waited for again.
        while asker.stuck.load(Ordering::Relaxed) {
            std::thread::yield_now();
        }
        assert_eq!(asker.ask(LONG, || 4).unwrap(), 4);
    }
}
