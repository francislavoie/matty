//! Finding a server and signing in to it. The rules and sentences are the
//! desktop app's (`matty-app/src/login.rs` and `live.rs`), without its AD/LDAP
//! choice: where a server has both kinds of account, it tries both.

use matty_api::models::{NameFormat, User, display_name_as};
use matty_api::{
    ApiError, Client, Credentials, NewPost, ProbeError, PushDevice, ServerCapabilities, SignedIn,
};
use matty_model::deeplink::{DeepLink, PageServer, page_server};
use matty_model::invites;
use matty_model::links::{self, LinkTarget};
use serde::{Deserialize, Serialize};

use crate::api::account::{
    AccountInfo, Arrival, BrowserChoice, BrowserStart, ServerInfo, SignInAnswer,
};

/// The scheme the server's page hands a browser sign-in back with.
const SCHEME: &str = "mattermost";

pub const STOPPED: &str = "Matty could not start its network thread. Close it and open it again.";

/// An account to open again, with its session. Kept in the phone's keychain.
#[derive(Clone, Serialize, Deserialize)]
pub struct Account {
    pub server: String,
    pub user_id: String,
    pub username: String,
    pub name: String,
    pub token: String,
    /// What a proxy in front of the server wants to hear, if there is one.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub secret: String,
}

impl Account {
    /// Who asks its server.
    pub fn client(&self) -> Result<Client, ApiError> {
        Ok(ask(&self.server, &self.secret)?.with_token(self.token.clone()))
    }
}

/// Who asks the server at `url`, through a proxy that may want a secret.
fn ask(url: &str, secret: &str) -> Result<Client, ApiError> {
    Ok(Client::new(url)?.with_preauth_secret(secret))
}

/// What to call an account in a list of them.
pub fn info(account: &str) -> Option<AccountInfo> {
    let account: Account = serde_json::from_str(account).ok()?;
    let client = Client::new(&account.server).ok()?;
    let server = &account.server;
    Some(AccountInfo {
        key: matty_sync::account_key(client.base_url(), &account.user_id),
        address: address(server).to_owned(),
        host: host(server).to_owned(),
        name: account.name,
        secret: account.secret,
    })
}

/// A server's address as lists show it: `http://` stays, as a warning.
fn address(url: &str) -> &str {
    url.strip_prefix("https://").unwrap_or(url)
}

pub fn with_secret(account: String, secret: String) -> String {
    match serde_json::from_str::<Account>(&account) {
        Ok(kept) => kept_as(&Account { secret, ..kept }),
        Err(_) => account,
    }
}

fn kept_as(account: &Account) -> String {
    serde_json::to_string(account).expect("text always becomes JSON")
}

/// Whether a link leads to a message, a channel, a person or a team to join on
/// an account's server.
pub fn opens_on(url: &str, account: &str) -> bool {
    serde_json::from_str::<Account>(account).is_ok_and(|account| leads_into(url, &account.server))
}

fn leads_into(url: &str, server: &str) -> bool {
    links::opens_on(url, server) || invites::is_invite(url, server, None)
}

/// Where a link from outside Matty leads. It only ever names a place to go
/// to: in particular, nobody signs in with the address that a server's page
/// hands a browser sign-in back with.
pub fn arrive(link: &str, accounts: &[String]) -> Arrival {
    let servers: Vec<String> = accounts
        .iter()
        .map(|account| serde_json::from_str::<Account>(account))
        .map(|account| account.map_or_else(|_| String::new(), |account| account.server))
        .collect();
    let servers: Vec<&str> = servers.iter().map(String::as_str).collect();
    match DeepLink::parse(link) {
        Some(DeepLink::Entity(url)) if !servers.is_empty() && names_a_place(&url) => {
            Arrival::Inside { account: 0, url }
        }
        Some(DeepLink::Page { host, path }) if !path.contains("/login/") => {
            match page_server(&host, &path, None, &servers) {
                PageServer::Saved { index, url } => {
                    // An invite says which one it is after the page.
                    let url = match link.split_once('?') {
                        Some((_, query)) if path.contains("/signup_user_complete") => {
                            format!("{url}?{query}")
                        }
                        _ => url,
                    };
                    if leads_into(&url, servers[index]) {
                        Arrival::Inside {
                            account: index as u32,
                            url,
                        }
                    } else {
                        Arrival::Nothing
                    }
                }
                PageServer::Unsaved { address } if server_url(&address).is_ok() => {
                    Arrival::Elsewhere { address }
                }
                _ => Arrival::Nothing,
            }
        }
        _ => Arrival::Nothing,
    }
}

/// Whether a `matty://` link is to a person or a channel by a name that one
/// can have.
fn names_a_place(url: &str) -> bool {
    let name = match links::route(url, None, &[]) {
        LinkTarget::User(name) | LinkTarget::Channel { name, .. } => name,
        _ => return false,
    };
    name.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
}

/// Ends an account's session on its server. False when the server did not
/// answer, so it may go on.
pub async fn end_session(account: &str) -> bool {
    let Some(client) = client(account) else {
        return true;
    };
    match run(async move { client.logout().await }).await {
        Some(Ok(())) => true,
        // It had ended before. The server names its own errors, unlike a proxy
        // or a Wi-Fi sign-in page in between.
        Some(Err(error)) => {
            error.id().is_some() && matches!(error, ApiError::Server { status: 401, .. })
        }
        None => false,
    }
}

/// Whether the account's server passes notifications on to this app. `None`
/// when it did not answer.
pub async fn can_notify(account: &str, platform: String, app: String) -> Option<bool> {
    let client = client(account)?;
    match run(async move { client.push_ready(&platform, &app).await }).await? {
        Ok(ready) => Some(ready),
        Err(error) => error.is_not_found().then_some(false),
    }
}

/// Has the server send the account's notifications to this phone.
pub async fn notify_here(account: &str, phone: crate::api::account::PushPhone) -> bool {
    let (Some(client), Some(info)) = (client(account), info(account)) else {
        return false;
    };
    let device = PushDevice {
        platform: phone.platform,
        app: phone.app,
        key: phone.key,
        token: phone.token,
        sandbox: phone.sandbox,
        account: info.key,
    };
    let sent = run(async move { client.set_push_device(&device).await }).await;
    matches!(sent, Some(Ok(())))
}

/// Sends what someone wrote in a notification, to the thread of `reply_to`.
/// Not through the outbox, as the account need not be the open one.
pub async fn answer_notice(
    account: &str,
    channel_id: String,
    reply_to: String,
    text: String,
) -> bool {
    let Ok(account) = serde_json::from_str::<Account>(account) else {
        return false;
    };
    let Ok(client) = account.client() else {
        return false;
    };
    let id = format!(
        "{}:{}",
        account.user_id,
        jiff::Timestamp::now().as_millisecond()
    );
    let post = NewPost::new(channel_id, text, id).reply_to(reply_to);
    let sent = run(async move { client.create_post(&post).await }).await;
    matches!(sent, Some(Ok(_)))
}

/// Marks a channel as read, or only the thread of `root_id` when there is one.
pub async fn read_notice(account: &str, channel_id: String, root_id: String) -> bool {
    let Ok(account) = serde_json::from_str::<Account>(account) else {
        return false;
    };
    let Ok(client) = account.client() else {
        return false;
    };
    let read = async move {
        if root_id.is_empty() {
            return client.view_channel(&channel_id, "").await;
        }
        let mut team = client.channel(&channel_id).await?.team_id;
        if team.is_empty() {
            // A direct message's threads are in every team.
            let teams = client.my_teams().await?;
            team = teams.into_iter().next().map_or(team, |team| team.id);
        }
        let now = jiff::Timestamp::now().as_millisecond();
        client
            .mark_thread_read(&account.user_id, &team, &root_id, now)
            .await
            .map(drop)
    };
    matches!(run(read).await, Some(Ok(())))
}

/// Who asks an account's server.
fn client(account: &str) -> Option<Client> {
    let account: Account = serde_json::from_str(account).ok()?;
    account.client().ok()
}

/// Runs a request on the network thread.
pub async fn run<T: Send + 'static>(
    request: impl Future<Output = T> + Send + 'static,
) -> Option<T> {
    matty_sync::io::run(request).recv().await.ok()
}

/// `Ok(None)` when it wants a secret, or a different one.
pub async fn check_server(address: &str, secret: String) -> Result<Option<ServerInfo>, String> {
    let url = server_url(address)?;
    let client = ask(&url, &secret);
    let answer = run(async move { client.map_err(ProbeError::Ping)?.probe().await })
        .await
        .ok_or(STOPPED)?;
    let found = match answer {
        Err(
            ProbeError::Ping(ApiError::PreauthRequired)
            | ProbeError::Config(ApiError::PreauthRequired),
        ) => return Ok(None),
        answer => answer.map_err(|error| probe_error(&url, &error))?,
    };
    found.minimum_supported().map_err(|old| old.to_string())?;
    Ok(Some(server_info(url, secret, &found)))
}

fn server_info(url: String, secret: String, found: &ServerCapabilities) -> ServerInfo {
    let own = found.email_login || found.username_login;
    let page = |path: &str| format!("{url}/{path}");
    let sso = &found.sso;
    let named = |name: &Option<String>, usual: &str| name.clone().unwrap_or_else(|| usual.into());
    let browser = [
        (sso.gitlab, "gitlab", named(&sso.gitlab_name, "GitLab")),
        (sso.google, "google", "Google".into()),
        (sso.office365, "office365", "Office 365".into()),
        (
            sso.openid,
            "openid",
            named(&sso.openid_name, "OpenID Connect"),
        ),
        (sso.saml, "saml", named(&sso.saml_name, "SAML")),
    ]
    .into_iter()
    .filter(|(on, ..)| *on)
    .map(|(_, id, name)| BrowserChoice {
        id: id.into(),
        name,
    })
    .collect();
    ServerInfo {
        host: host(&url).to_owned(),
        address: address(&url).to_owned(),
        password: own,
        ldap: found.ldap,
        browser,
        forgot_password: found.forgot_password.as_ref().filter(|_| own).map(|link| {
            // Only a web page: the phone would open any app's link.
            let web = link.starts_with("https://")
                || (url.starts_with("http://") && link.starts_with("http://"));
            if web {
                link.clone()
            } else {
                page("reset_password")
            }
        }),
        sign_up: found.open_sign_up.then(|| page("signup_user_complete")),
        url,
        secret,
        rules: found.phone_rules.into(),
    }
}

/// The address to ask from what someone typed: `https://` unless they said
/// otherwise, and nothing after a team's name in a pasted link.
fn server_url(typed: &str) -> Result<String, String> {
    const INVALID: &str = "That does not look like a server address.";
    let typed = typed.split(['?', '#']).next().unwrap_or_default().trim();
    if typed.is_empty() {
        return Err("Enter your server's address, like chat.example.com.".into());
    }
    let full = match typed.split_once("://") {
        Some(_) => typed.to_owned(),
        None => format!("https://{typed}"),
    };
    let url = url::Url::parse(&full).map_err(|_| INVALID)?;
    if !matches!(url.scheme(), "https" | "http") {
        return Err("The address has to start with https://.".into());
    }
    let named = match url.host() {
        Some(url::Host::Domain(name)) => name.contains('.') || name == "localhost",
        Some(_) => true,
        None => false,
    };
    if !named || !url.username().is_empty() || url.password().is_some() {
        return Err(INVALID.into());
    }
    // `/team/channels/name` and the like are pages; what is before the team is
    // the server's own path.
    let mut path: Vec<&str> = url
        .path()
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    if let [.., _team, "channels" | "messages" | "pl", _] = path[..] {
        path.truncate(path.len() - 3);
    }
    let port = url.port().map_or(String::new(), |port| format!(":{port}"));
    let place = path.iter().map(|part| format!("/{part}"));
    Ok(format!(
        "{}://{}{port}{}",
        url.scheme(),
        url.host_str().unwrap_or_default(),
        place.collect::<String>()
    ))
}

/// `chat.example.com` from `https://chat.example.com/sub`.
pub fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    rest.split('/').next().unwrap_or(rest)
}

pub async fn sign_in(
    server: ServerInfo,
    ldap: bool,
    login: String,
    password: String,
    code: String,
) -> SignInAnswer {
    let client = ask(&server.url, &server.secret);
    let answer = run(async move {
        let credentials = Credentials {
            login_id: login.trim().to_owned(),
            password,
            mfa_token: Some(code.trim().to_owned()).filter(|code| !code.is_empty()),
            ldap_only: ldap,
            ..Default::default()
        };
        client?.login(&credentials).await
    });
    signed_in(&server, Some(ldap), answer.await)
}

pub async fn sign_in_with_token(server: ServerInfo, token: String) -> SignInAnswer {
    let client = ask(&server.url, &server.secret);
    let answer = run(async move { client?.login_personal_access_token(token.trim()).await }).await;
    if let Some(Err(ApiError::Server { status: 401, .. })) = answer {
        return SignInAnswer::Failed {
            message: "The server didn't accept that token. Check that you copied all of it and that it is still active.".into(),
        };
    }
    signed_in(&server, None, answer)
}

pub fn start_browser(server: &ServerInfo, id: &str) -> BrowserStart {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).expect("the phone has random numbers");
    let token: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    let path = match id {
        "saml" => "login/sso/saml".to_owned(),
        id => format!("oauth/{id}/login"),
    };
    BrowserStart {
        url: format!("{}/{path}?desktop_token={token}", server.url),
        scheme: SCHEME.into(),
        token,
    }
}

pub async fn finish_browser(
    server: ServerInfo,
    started: &BrowserStart,
    opened: &str,
) -> SignInAnswer {
    let refused = || SignInAnswer::Failed {
        message: "The server didn't accept the browser sign-in. Try again.".into(),
    };
    let Some(token) = handed_back(started, opened) else {
        return refused();
    };
    let client = ask(&server.url, &server.secret);
    let answer = run(async move { client?.login_desktop_token(&token, "").await }).await;
    match answer {
        Some(Err(ApiError::Server { status: 401, .. })) => refused(),
        answer => signed_in(&server, None, answer),
    }
}

/// The server's token in the address its page opened, if that page belongs to
/// the sign-in that was started.
fn handed_back(started: &BrowserStart, opened: &str) -> Option<String> {
    let url = url::Url::parse(opened).ok()?;
    let value = |key: &str| {
        let found = url.query_pairs().find(|(name, _)| name == key);
        found
            .map(|(_, value)| value.into_owned())
            .filter(|value| !value.is_empty())
    };
    let ours = url.scheme() == started.scheme
        && url.path().trim_end_matches('/').ends_with("/login/desktop")
        && value("client_token")? == started.token;
    ours.then(|| value("server_token")).flatten()
}

/// `ldap` is set for a sign-in with a password, to the company's directory or
/// not.
fn signed_in(
    server: &ServerInfo,
    ldap: Option<bool>,
    answer: Option<Result<SignedIn, ApiError>>,
) -> SignInAnswer {
    let failed = |message: String| SignInAnswer::Failed { message };
    match answer {
        None => failed(STOPPED.into()),
        Some(Ok(SignedIn { client, user })) => match client.token_value() {
            Some(token) => SignInAnswer::Done {
                account: saved(server, &user, token),
            },
            None => failed("The server did not start a session. Try again.".into()),
        },
        Some(Err(error)) => sign_in_error(server, ldap, &error),
    }
}

fn saved(server: &ServerInfo, user: &User, token: &str) -> String {
    kept_as(&Account {
        server: server.url.clone(),
        user_id: user.id.clone(),
        username: user.username.clone(),
        name: display_name_as(user, NameFormat::default()),
        token: token.to_owned(),
        secret: server.secret.clone(),
    })
}

fn sign_in_error(server: &ServerInfo, ldap: Option<bool>, error: &ApiError) -> SignInAnswer {
    let host = &server.host;
    let message = match (error, error.id()) {
        (ApiError::MfaRequired, _) => return SignInAnswer::NeedsCode,
        (
            _,
            Some(
                "api.user.check_user_login_attempts.too_many.app_error"
                | "api.user.check_user_login_attempts.too_many_ldap.app_error",
            ),
        ) => "This account is locked after too many failed attempts. Reset your password or ask your server's administrator to unlock it.".into(),
        (_, Some("api.user.login.inactive.app_error")) => {
            "This account is deactivated. Ask your server's administrator to reactivate it.".into()
        }
        (_, Some("api.user.login.not_verified.app_error")) => {
            "Verify your email address first, with the link the server sent you.".into()
        }
        (ApiError::Server { status: 401, .. }, id)
            if ldap.is_some() && id.is_none_or(wrong_credentials) =>
        {
            return SignInAnswer::WrongPassword {
                message: if ldap == Some(true) {
                    "Wrong AD/LDAP username or password."
                } else {
                    "Wrong email, username or password."
                }
                .into(),
            };
        }
        (ApiError::Server { status, .. }, _) if having_trouble(*status) => trouble(host),
        // A Mattermost error says it in its own words.
        (ApiError::Server { message, .. }, Some(_)) if !message.is_empty() => message.clone(),
        (ApiError::Server { .. }, _) => {
            format!("{host} didn't accept the sign-in. Check the address and try again.")
        }
        (ApiError::RateLimited, _) => {
            "Too many tries in a row. Wait a moment and try again.".into()
        }
        (error, _) => server_error(&server.url, error),
    };
    SignInAnswer::Failed { message }
}

fn wrong_credentials(id: &str) -> bool {
    [
        "invalid_credentials",
        "check_user_password",
        "invalid_password",
        "do_login",
    ]
    .iter()
    .any(|known| id.contains(known))
}

fn having_trouble(status: u16) -> bool {
    status >= 500 && status != 501
}

fn trouble(host: &str) -> String {
    format!("{host} is having trouble right now. Try again in a minute.")
}

fn probe_error(url: &str, error: &ProbeError) -> String {
    let host = host(url);
    match error {
        ProbeError::Ping(ApiError::Server { status, .. })
        | ProbeError::Config(ApiError::Server { status, .. })
            if having_trouble(*status) =>
        {
            trouble(host)
        }
        ProbeError::Ping(ApiError::Server { .. } | ApiError::Decode(_)) => {
            format!("{host} answered, but it is not a Mattermost server. Check the address.")
        }
        ProbeError::Unhealthy(_) => format!(
            "The Mattermost server at {host} says it is not working right now. Try again later or ask its administrator."
        ),
        ProbeError::Config(ApiError::Server { .. } | ApiError::Decode(_)) => format!(
            "The Mattermost server at {host} did not share its sign-in settings. Try again or ask its administrator."
        ),
        ProbeError::Ping(error) | ProbeError::Config(error) => server_error(url, error),
    }
}

/// The sentence for a request that never got a Mattermost answer.
fn server_error(url: &str, error: &ApiError) -> String {
    let host = host(url);
    match error {
        // Already a sentence that names what is wrong with the certificate.
        ApiError::Tls(text) => text.clone(),
        ApiError::Timeout => {
            format!("{host} did not answer in time. Check the address and try again.")
        }
        ApiError::Redirected { location } if location.contains("://") => {
            let end = location.find("/api/v4").unwrap_or(location.len());
            let other = location[..end].trim_end_matches('/');
            format!("That address sends Matty to {other}. Enter that address instead.")
        }
        ApiError::InvalidUrl(_) => "That does not look like a server address.".into(),
        ApiError::PreauthRequired => {
            format!("{host} has a new authentication secret. Go back and connect to it again.")
        }
        _ => format!("Can't reach {host}. Check the address and your connection."),
    }
}
