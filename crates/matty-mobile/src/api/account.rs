//! Signing in to a server, and opening the account again later.

use std::collections::HashMap;

use super::rows::CoreEvent;
use crate::api::rows::{Notice, PhoneRules};
use crate::frb_generated::StreamSink;
use crate::{account, session, watch};

/// What a server's address led to.
#[derive(Clone, Debug)]
pub enum ServerAnswer {
    /// A Mattermost server, and how it lets people sign in.
    Found {
        /// The server.
        server: ServerInfo,
    },
    /// A proxy in front of the server lets nobody through without its
    /// authentication secret. If there was one, it is wrong.
    NeedsSecret,
    /// Nobody can sign in there.
    Failed {
        /// Why, in a sentence.
        message: String,
    },
}

/// A server someone can sign in to.
#[derive(Clone, Debug)]
pub struct ServerInfo {
    /// Its full address, which signing in takes.
    pub url: String,
    /// The address as people write it, without `https://`.
    pub host: String,
    /// What an account on it has as its `AccountInfo::address`.
    pub address: String,
    /// It takes the name and password of its own accounts.
    pub password: bool,
    /// It takes those of the company's directory (AD/LDAP).
    pub ldap: bool,
    /// The pages to sign in on instead, such as GitLab's.
    pub browser: Vec<BrowserChoice>,
    /// Where to reset a password, if the server offers it.
    pub forgot_password: Option<String>,
    /// Where to make an account, if anyone may.
    pub sign_up: Option<String>,
    /// The authentication secret it was found with, or empty.
    pub secret: String,
    /// What its admin asks of phones, as far as it says before someone has
    /// signed in.
    pub rules: PhoneRules,
}

/// A way to sign in on a web page.
#[derive(Clone, Debug)]
pub struct BrowserChoice {
    /// What `start_browser` takes.
    pub id: String,
    /// The name on its button.
    pub name: String,
}

/// A sign-in that goes on in a browser.
#[derive(Clone, Debug)]
pub struct BrowserStart {
    /// The page to open.
    pub url: String,
    /// The page ends by opening an address with this scheme.
    pub scheme: String,
    /// What `finish_browser` checks that address against.
    pub token: String,
}

/// How signing in went.
#[derive(Clone, Debug)]
pub enum SignInAnswer {
    /// Signed in.
    Done {
        /// What `open_account` takes. It holds the session: keep it in the
        /// phone's keychain and nowhere else.
        account: String,
    },
    /// The account has multi-factor authentication: ask for the code and sign
    /// in again with it.
    NeedsCode,
    /// The name or the password is wrong.
    WrongPassword {
        /// What to say under the password.
        message: String,
    },
    /// Something else is wrong.
    Failed {
        /// Why, in a sentence.
        message: String,
    },
}

/// Finds the server at an address as someone typed it. `secret` is the one
/// its proxy asks for, once the answer was `NeedsSecret`, or empty.
pub async fn check_server(address: String, secret: String) -> ServerAnswer {
    match account::check_server(&address, secret).await {
        Ok(Some(server)) => ServerAnswer::Found { server },
        Ok(None) => ServerAnswer::NeedsSecret,
        Err(message) => ServerAnswer::Failed { message },
    }
}

/// Signs in with a password. `code` is the one from an authenticator app, once
/// the answer was `NeedsCode`, or empty. With `ldap` only the company's
/// directory is asked, without it the server's own accounts first.
pub async fn sign_in(
    server: ServerInfo,
    ldap: bool,
    login: String,
    password: String,
    code: String,
) -> SignInAnswer {
    account::sign_in(server, ldap, login, password, code).await
}

/// Signs in with a personal access token.
pub async fn sign_in_with_token(server: ServerInfo, token: String) -> SignInAnswer {
    account::sign_in_with_token(server, token).await
}

/// Where a sign-in on a web page starts.
#[flutter_rust_bridge::frb(sync)]
pub fn start_browser(server: ServerInfo, id: String) -> BrowserStart {
    account::start_browser(&server, &id)
}

/// Finishes it with the address the page opened at the end.
pub async fn finish_browser(
    server: ServerInfo,
    started: BrowserStart,
    opened: String,
) -> SignInAnswer {
    account::finish_browser(server, &started, &opened).await
}

/// An account someone signed in to, as a list of them shows it.
#[derive(Clone, Debug)]
pub struct AccountInfo {
    /// What tells it from the others: its server and its user.
    pub key: String,
    /// The server's address as someone types it.
    pub address: String,
    /// The same without `http://`.
    pub host: String,
    /// The user's name.
    pub name: String,
    /// The authentication secret the server's proxy asks for, or empty.
    pub secret: String,
}

/// What `sign_in` answered, read. Null when it cannot be read.
#[flutter_rust_bridge::frb(sync)]
pub fn account_info(account: String) -> Option<AccountInfo> {
    account::info(&account)
}

/// The account with another authentication secret for its server's proxy.
#[flutter_rust_bridge::frb(sync)]
pub fn with_secret(account: String, secret: String) -> String {
    account::with_secret(account, secret)
}

/// Whether a link leads to a message, a channel, a person or a team to join on
/// an account's server.
#[flutter_rust_bridge::frb(sync)]
pub fn opens_on(url: String, account: String) -> bool {
    account::opens_on(&url, &account)
}

/// Where a link leads that another app opened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arrival {
    /// Nowhere in Matty.
    Nothing,
    /// To a server the user is not signed in to.
    Elsewhere {
        /// What to add it by, as `check_server` takes it.
        address: String,
    },
    /// To a message, a channel, a person or a team to join.
    Inside {
        /// Which of the accounts it is on.
        account: u32,
        /// The link to follow there.
        url: String,
    },
}

/// Reads a `matty://` or `mattermost://` link from outside Matty, which
/// anyone can have made. `accounts` are the user's, the open one first.
#[flutter_rust_bridge::frb(sync)]
pub fn arrive(link: String, accounts: Vec<String>) -> Arrival {
    account::arrive(&link, &accounts)
}

/// Ends an account's session on its server, also when that was done before.
/// False when the server did not answer, so it may go on.
pub async fn end_session(account: String) -> bool {
    account::end_session(&account).await
}

/// Closes an account that is not open, and deletes what the phone has of it.
/// Its session is left as it is.
pub async fn leave_account(key: String, files: String, cache: String) -> bool {
    watch::close(&key);
    forget_account(key, files, cache).await
}

/// Deletes what the phone has of the account with this `key`. False when some
/// of it is still there.
pub async fn forget_account(key: String, files: String, cache: String) -> bool {
    // It names files to delete, so it has to be one of Matty's own.
    matty_sync::is_account_key(&key) && session::Files::new(&key, &files, &cache).forget()
}

/// A number for `open_account` or `open_demo`, to ask for right before. Of
/// two that open at once, the one with the higher number stays.
#[flutter_rust_bridge::frb(sync)]
pub fn next_opening() -> u32 {
    session::next_opening()
}

/// Opens an account someone signed in to. What the phone has of it shows at
/// once, then what the server says. `files` and `cache` are the app's folders
/// for its data and for what it can load again. The stream ends when the
/// account is signed out or another workspace opens. When `account` or what
/// the phone has of it cannot be read, the user has to sign in again.
/// `channel_words` are what `set_channel_words` answered, by channel.
pub fn open_account(
    events: StreamSink<CoreEvent>,
    opening: u32,
    account: String,
    team_id: String,
    files: String,
    cache: String,
    channel_words: HashMap<String, Vec<String>>,
) {
    let changes = events.clone();
    let opened = session::open_account(opening, &account, team_id, &files, &cache, move |event| {
        changes.add(event).is_ok()
    });
    if opened.is_ok() {
        // Only this account: another one may have opened in its place meanwhile.
        if let Some(info) = crate::account::info(&account) {
            session::act_on(&info.key, |session| {
                session.know_channel_words(channel_words)
            });
        }
    } else {
        let _ = events.add(CoreEvent::SignedOut { expired: true });
    }
}

/// Ends the session here and on the server, and deletes what the phone has of
/// the account. `CoreEvent::SignedOut` follows.
pub fn sign_out() {
    if let Some(session) = session::current() {
        session.sign_out();
    }
}

/// Whether an account's server passes notifications on to this app, which
/// takes a plugin there. `platform` is `apple` or `android`, and `app` what
/// they know the app as. Null when the server did not answer.
pub async fn can_notify(account: String, platform: String, app: String) -> Option<bool> {
    account::can_notify(&account, platform, app).await
}

/// This phone, as a server has to know it to send notifications here.
pub struct PushPhone {
    /// `apple` or `android`.
    pub platform: String,
    /// What they know the app as.
    pub app: String,
    /// What they call the app on this phone.
    pub token: String,
    /// Whether Apple's test service delivers to this build.
    pub sandbox: bool,
    /// The account's key on this phone, which the server seals with. Empty
    /// when the phone has none.
    pub key: String,
}

/// Has the server send an account's notifications to this phone, until its
/// session ends. False when that did not work.
pub async fn notify_here(account: String, phone: PushPhone) -> bool {
    account::notify_here(&account, phone).await
}

/// Sends what the user wrote in a notification about a message to the thread
/// of `reply_to`. False when that did not work.
pub async fn answer_notice(
    account: String,
    channel_id: String,
    reply_to: String,
    text: String,
) -> bool {
    account::answer_notice(&account, channel_id, reply_to, text).await
}

/// Marks a notification's channel as read, or its thread when it has one.
/// False when that did not work.
pub async fn read_notice(account: String, channel_id: String, root_id: String) -> bool {
    account::read_notice(&account, channel_id, root_id).await
}

/// What is unread on an account that is not open.
#[derive(Clone, Debug, PartialEq)]
pub struct Elsewhere {
    /// Messages that mention the user, and direct ones.
    pub mentions: i32,
    /// Whether anything is, in a channel that is not muted.
    pub unread: bool,
    /// The server ended the session, so the user has to sign in again.
    pub ended: bool,
    /// Something to notify the user about, said once.
    pub notice: Option<Notice>,
}

/// Keeps an account that is not open connected, and says what is unread on it.
/// The stream ends when it is opened, signed out or not watched any more.
pub fn watch_account(events: StreamSink<Elsewhere>, account: String, files: String, cache: String) {
    let _ = watch::start(&account, &files, &cache, move |now| events.add(now).is_ok());
}

/// Closes the connection of an account that is not open.
#[flutter_rust_bridge::frb(sync)]
pub fn unwatch_account(key: String) {
    watch::stop(&key);
}

/// The app is on screen again. After a `long` while it connects again at once.
/// Otherwise it makes sure that the connection still works.
pub fn resumed(long: bool) {
    if long {
        watch::reconnect();
        session::send(matty_sync::Command::Reconnect);
    } else {
        session::send(matty_sync::Command::CheckConnection);
    }
}
