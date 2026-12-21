//! The HTTP core: base URL, session token, JSON helpers, error mapping and
//! rate-limit handling.

use std::{fmt, future::Future, pin::Pin, sync::Arc, time::Duration};

use bytes::Bytes;
use reqwest::{Method, StatusCode, header};
use serde::{
    Serialize,
    de::{DeserializeOwned, IgnoredAny},
};
use tokio::sync::{Semaphore, watch};
use url::Url;

use crate::{ApiError, Result};

/// Tries per request when the server answers 429, including the first.
pub const MAX_TRIES: u32 = 3;
/// The longest Matty waits before retrying a rate-limited request.
const MAX_BACKOFF: Duration = Duration::from_secs(30);
const TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(not(target_family = "wasm"))]
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// How long the requests moved to a new pool wait for the first of them.
/// All at once they would each open a connection, where HTTP/2 needs one
/// for all; but one slow answer must not hold up the rest.
const FIRST_FOR: Duration = Duration::from_secs(3);
/// How long an upload may take in all; the usual timeout is for requests
/// that send little.
pub(crate) const UPLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
/// Redirects followed within the server's own host, and for an outside
/// image, at most. On the web the browser follows them instead.
const MAX_REDIRECTS: usize = 5;

/// Waits between retries. Swapped for a fake in tests.
pub trait Sleeper: Send + Sync + 'static {
    /// Resolves after `duration`.
    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>>;
}

/// Sleeps on the tokio timer.
#[derive(Debug, Default)]
pub struct TokioSleeper;

impl Sleeper for TokioSleeper {
    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        Box::pin(crate::rt::sleep(duration))
    }
}

/// A session token. Its `Debug` never shows the value.
#[derive(Clone)]
struct Token(String);

impl fmt::Debug for Token {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Token([redacted])")
    }
}

/// Asks a proxy in front of the server to let a request through.
const PREAUTH_SECRET: &str = "X-Mattermost-Preauth-Secret";

/// Whether an answer is from a proxy in front of the server that wants an
/// authentication secret, or a different one.
pub(crate) fn wants_preauth(status: StatusCode, headers: &header::HeaderMap) -> bool {
    status == StatusCode::FORBIDDEN
        && headers
            .get("x-reject-reason")
            .is_some_and(|reason| reason.as_bytes().eq_ignore_ascii_case(b"pre-auth"))
}

// The platform token of the user agent, as a browser on it writes it.
#[cfg(target_os = "macos")]
macro_rules! platform {
    () => {
        "Macintosh; Intel Mac OS X 10_15_7"
    };
}
#[cfg(target_os = "ios")]
macro_rules! platform {
    () => {
        "iPhone; CPU iPhone OS 18_0 like Mac OS X"
    };
}
#[cfg(target_os = "android")]
macro_rules! platform {
    () => {
        "Linux; Android 15"
    };
}
#[cfg(target_os = "windows")]
macro_rules! platform {
    () => {
        "Windows NT 10.0; Win64; x64"
    };
}
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
macro_rules! platform {
    () => {
        "X11; Linux aarch64"
    };
}
#[cfg(not(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "android",
    target_os = "windows",
    all(target_os = "linux", target_arch = "aarch64")
)))]
macro_rules! platform {
    () => {
        "X11; Linux x86_64"
    };
}
/// The user agent Matty sends: the server reads the platform from the
/// browser-style token in parentheses, so Security lists a Matty session
/// as "Linux" or "Mac OS" rather than an unknown device (#979). A phone's
/// sessions also last as long as the server lets those of phones.
pub const USER_AGENT: &str = concat!(
    "Mozilla/5.0 (",
    platform!(),
    ") Matty/",
    env!("CARGO_PKG_VERSION")
);

/// What every HTTP client of the app has, with no connections open yet.
#[cfg(not(target_family = "wasm"))]
fn http_builder() -> Result<reqwest::ClientBuilder> {
    Ok(reqwest::Client::builder()
        .user_agent(USER_AGENT)
        .timeout(TIMEOUT)
        .connect_timeout(CONNECT_TIMEOUT)
        .connector_layer(crate::aside::Aside)
        .tls_backend_preconfigured(crate::tls::client_config(crate::tls::HTTP_ALPN)?))
}

/// Sends requests to public addresses and to `trusted` names. It follows no
/// redirect by itself, so that each is checked.
#[cfg(not(target_family = "wasm"))]
fn public_client(trusted: Option<&Url>) -> Result<reqwest::Client> {
    http_builder()?
        .redirect(reqwest::redirect::Policy::none())
        .dns_resolver(crate::public::PublicNames::new(trusted))
        .build()
        .map_err(ApiError::from_transport)
}

/// Follows a redirect only to the host (and port) it came from, and not out of
/// `https`: the session token and requests stay on the server. Any other
/// redirect comes back as the 3xx response, which [`Client::send`] turns into
/// [`ApiError::Redirected`].
#[cfg(not(target_family = "wasm"))]
fn same_host_redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let from = attempt.previous().last();
        let same = from.is_some_and(|from| stays_on_server(from, attempt.url()));
        if same && attempt.previous().len() <= MAX_REDIRECTS {
            attempt.follow()
        } else {
            attempt.stop()
        }
    })
}

#[cfg(not(target_family = "wasm"))]
fn stays_on_server(from: &Url, to: &Url) -> bool {
    from.host_str() == to.host_str()
        && from.port_or_known_default() == to.port_or_known_default()
        && (from.scheme() == to.scheme() || to.scheme() == "https")
}

fn normalize_base(input: &str) -> Result<Url> {
    let trimmed = input.trim();
    let with_scheme = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let mut url = Url::parse(&with_scheme).map_err(|e| ApiError::InvalidUrl(e.to_string()))?;
    if !matches!(url.scheme(), "https" | "http") {
        return Err(ApiError::InvalidUrl(format!(
            "unsupported scheme `{}`",
            url.scheme()
        )));
    }
    if url.host_str().is_none_or(str::is_empty) {
        return Err(ApiError::InvalidUrl("the URL has no host".into()));
    }
    // A server may live under a subpath; keep it, with a trailing slash so
    // joins land inside it.
    if !url.path().ends_with('/') {
        let path = format!("{}/", url.path());
        url.set_path(&path);
    }
    url.set_query(None);
    url.set_fragment(None);
    Ok(url)
}

/// The answer to a conditional bytes request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fetched {
    /// The cached copy is still current (HTTP 304).
    NotModified,
    /// New content.
    Fresh {
        /// The body.
        bytes: Bytes,
        /// The `ETag` to send next time.
        etag: Option<String>,
        /// The `Content-Type`.
        content_type: Option<String>,
    },
}

/// The largest outside image [`Client::outside_image`] takes, in bytes.
pub const MAX_OUTSIDE_IMAGE: u64 = 20 * 1024 * 1024;

/// The HTTP clients with their open connections.
#[derive(Clone)]
struct Pool {
    http: reqwest::Client,
    /// For what is not on the server, see [`Client::outside_image`].
    outside: reqwest::Client,
    /// Requests moved here from an older pool let one go first, see
    /// [`FIRST_FOR`]. Closed once any request is through.
    first: Arc<Semaphore>,
}

impl Pool {
    #[cfg(not(target_family = "wasm"))]
    fn connect(base: &Url) -> Result<Self> {
        let http = http_builder()?
            .redirect(same_host_redirects())
            .build()
            .map_err(ApiError::from_transport)?;
        Ok(Self::new(http, public_client(Some(base))?))
    }

    fn new(http: reqwest::Client, outside: reqwest::Client) -> Self {
        Self {
            http,
            outside,
            first: Arc::new(Semaphore::new(1)),
        }
    }
}

/// The most a file fetched into memory ([`Client::file`]) may be, whatever
/// size the server reports for it.
pub const MAX_FETCHED_FILE: u64 = 256 * 1024 * 1024;

/// A Mattermost REST v4 client for one server and, optionally, one session.
#[derive(Clone)]
pub struct Client {
    /// One for all clones of this client, see [`Client::fresh_connections`].
    pool: watch::Sender<Pool>,
    base: Url,
    token: Option<Token>,
    /// See [`Client::with_preauth_secret`]. Marked sensitive, so its `Debug`
    /// never shows the value.
    preauth_secret: Option<header::HeaderValue>,
    sleeper: Arc<dyn Sleeper>,
    /// Called when the server says the session is over, see
    /// [`Client::on_session_expired`].
    expired: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The WebSocket's id for this session, see [`Client::with_connection_id`].
    connection_id: Option<Arc<str>>,
}

/// The error id Mattermost gives a request whose session was revoked or
/// ran out.
pub(crate) const SESSION_EXPIRED: &str = "api.context.session_expired.app_error";

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("base", &self.base.as_str())
            .field("token", &self.token)
            .field("preauth_secret", &self.preauth_secret)
            .finish_non_exhaustive()
    }
}

/// The image `response` answers with: an `image/*`, untyped or octet-stream
/// body of at most [`MAX_OUTSIDE_IMAGE`] bytes.
pub(crate) async fn image_body(response: reqwest::Response) -> Result<Fetched> {
    let content_type = text(response.headers(), "content-type");
    // Some hosts serve images untyped or as `binary/octet-stream`, as
    // the S3 bucket behind Figma's previews does (#756); a browser
    // sniffs those, and so does the app. Anything else typed, such as
    // a page, is refused.
    if !content_type
        .as_deref()
        .is_none_or(|kind| kind.starts_with("image/") || kind.contains("octet-stream"))
    {
        return Err(ApiError::Decode(format!(
            "not an image: {}",
            content_type.unwrap_or_default()
        )));
    }
    let bytes = read_capped(response, MAX_OUTSIDE_IMAGE, "image too large").await?;
    Ok(Fetched::Fresh {
        bytes,
        etag: None,
        content_type,
    })
}

impl Client {
    /// A client for the server at `base_url` with no session. The URL may omit
    /// the scheme, in which case `https://` is assumed (PLAN §4.5).
    pub fn new(base_url: impl AsRef<str>) -> Result<Self> {
        let base = normalize_base(base_url.as_ref())?;
        #[cfg(not(target_family = "wasm"))]
        let pool = Pool::connect(&base)?;
        // The browser owns TLS and redirects on the web (a fetch drops the
        // `Authorization` header on a redirect to another origin), and the
        // timeout goes on each request.
        #[cfg(target_family = "wasm")]
        let pool = Pool::new(reqwest::Client::new(), reqwest::Client::new());
        Ok(Self {
            pool: watch::Sender::new(pool),
            base,
            token: None,
            preauth_secret: None,
            sleeper: Arc::new(TokioSleeper),
            expired: None,
            connection_id: None,
        })
    }

    /// Leaves the open connections behind, for this client and its clones:
    /// for when the network changed. A connection from before is then often
    /// dead without looking it, and every request sent on it would wait out
    /// its whole timeout. A `GET` still waiting for its answer is asked
    /// again on a new connection; anything else on its way, such as an
    /// upload, a download or a post, finishes where it is. On the web the
    /// browser looks after its connections, and this does nothing.
    pub fn fresh_connections(&self) {
        #[cfg(not(target_family = "wasm"))]
        if let Ok(pool) = Pool::connect(&self.base) {
            self.pool.send_replace(pool);
        }
    }

    /// The HTTP client to send a request with now.
    pub(crate) fn http(&self) -> reqwest::Client {
        self.pool.borrow().http.clone()
    }

    /// The same client, waiting between retries with `sleeper`.
    pub fn with_sleeper(&self, sleeper: impl Sleeper) -> Self {
        Self {
            sleeper: Arc::new(sleeper),
            ..self.clone()
        }
    }

    /// The same client, signed in with `token`.
    pub fn with_token(&self, token: impl Into<String>) -> Self {
        Self {
            token: Some(Token(token.into())),
            ..self.clone()
        }
    }

    /// The same client, sending `secret` with everything it asks of the
    /// server: a proxy in front of the server may let only those requests
    /// through, see [`ApiError::PreauthRequired`]. Empty for none. Not on the
    /// web, where a browser can't put it on the WebSocket.
    #[cfg(not(target_family = "wasm"))]
    pub fn with_preauth_secret(&self, secret: impl Into<String>) -> Self {
        let secret = secret.into();
        // One that no header can hold, such as two lines, is wrong anyway.
        let value = Some(secret.trim())
            .filter(|secret| !secret.is_empty())
            .and_then(|secret| header::HeaderValue::from_bytes(secret.as_bytes()).ok())
            .map(|mut value| {
                value.set_sensitive(true);
                value
            });
        Self {
            preauth_secret: value,
            ..self.clone()
        }
    }

    /// The header for [`Client::with_preauth_secret`]. Only for requests to
    /// the server itself.
    pub(crate) fn preauth_header(&self) -> Option<(header::HeaderName, header::HeaderValue)> {
        let name = header::HeaderName::from_bytes(PREAUTH_SECRET.as_bytes()).ok()?;
        Some((name, self.preauth_secret.clone()?))
    }

    fn preauthorized(&self, request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
        match self.preauth_header() {
            Some((name, value)) => request.header(name, value),
            None => request,
        }
    }

    /// The same server and session with connections of its own, for work
    /// on another runtime: a pooled connection runs on the runtime that
    /// opened it and dies with it.
    pub fn with_own_connections(&self) -> Result<Self> {
        let fresh = Self::new(self.base.as_str())?;
        Ok(Self {
            pool: fresh.pool,
            connection_id: None,
            ..self.clone()
        })
    }

    /// The same client, calling `hook` whenever a signed-in request is
    /// refused because the session is over (revoked, or past its length),
    /// so the app can sign out at once as the official client does, rather
    /// than at the next reconnect.
    pub fn on_session_expired(&self, hook: impl Fn() + Send + Sync + 'static) -> Self {
        Self {
            expired: Some(Arc::new(hook)),
            ..self.clone()
        }
    }

    /// The same client, naming the WebSocket connection `id` on the writes
    /// whose events the server then leaves off that connection, as the
    /// official client does with its `Connection-Id` header. Without it a
    /// change comes back as an event for something already superseded here,
    /// such as a draft saved a moment before it was sent.
    pub fn with_connection_id(&self, id: impl Into<Arc<str>>) -> Self {
        let id = id.into();
        Self {
            connection_id: (!id.is_empty()).then_some(id),
            ..self.clone()
        }
    }

    /// The connection [`Client::with_connection_id`] named.
    pub fn connection_id(&self) -> Option<&str> {
        self.connection_id.as_deref()
    }

    /// The `Connection-Id` header for [`Client::with_connection_id`].
    pub(crate) fn connection_header(&self) -> Vec<(header::HeaderName, String)> {
        self.connection_id
            .iter()
            .map(|id| {
                (
                    header::HeaderName::from_static("connection-id"),
                    id.to_string(),
                )
            })
            .collect()
    }

    /// [`Client::checked`], telling [`Client::on_session_expired`]'s hook
    /// when the server refused the session.
    async fn checked_signed_in(&self, response: reqwest::Response) -> Result<reqwest::Response> {
        let result = Self::checked(response).await;
        if let (Some(hook), Some(_), Err(error)) = (&self.expired, &self.token, &result)
            && error.session_over()
        {
            hook();
        }
        result
    }

    /// The server's base URL, always ending in `/`.
    pub fn base_url(&self) -> &Url {
        &self.base
    }

    /// The session token, for the WebSocket's authentication challenge and
    /// for keeping the session in the system's credential store.
    pub fn token_value(&self) -> Option<&str> {
        self.token.as_ref().map(|t| t.0.as_str())
    }

    /// The URL for an API v4 path such as `users/me`.
    pub fn api_url(&self, path: &str) -> Result<Url> {
        self.base
            .join("api/v4/")
            .and_then(|api| api.join(path.trim_start_matches('/')))
            .map_err(|e| ApiError::InvalidUrl(e.to_string()))
    }

    /// `GET` an API path and decode its JSON.
    pub async fn get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.json(Method::GET, path, &[], None::<&()>).await
    }

    /// `GET` with query parameters.
    pub async fn get_query<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T> {
        self.json(Method::GET, path, query, None::<&()>).await
    }

    /// `POST` a JSON body and decode the JSON answer.
    pub async fn post<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T> {
        self.json(Method::POST, path, &[], Some(body)).await
    }

    /// `POST` with query parameters and no body, and decode the JSON
    /// answer.
    pub(crate) async fn post_query<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T> {
        self.json(Method::POST, path, query, None::<&()>).await
    }

    /// `POST` a JSON body with query parameters and decode the JSON answer.
    pub async fn post_body_query<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: &B,
    ) -> Result<T> {
        self.json(Method::POST, path, query, Some(body)).await
    }

    /// `PUT` a JSON body with query parameters and decode the JSON answer.
    pub async fn put_body_query<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
        body: &B,
    ) -> Result<T> {
        self.json(Method::PUT, path, query, Some(body)).await
    }

    /// `PUT` a JSON body and decode the JSON answer.
    pub async fn put<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T> {
        self.json(Method::PUT, path, &[], Some(body)).await
    }

    /// `PATCH` a JSON body and decode the JSON answer.
    pub async fn patch<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T> {
        self.json(Method::PATCH, path, &[], Some(body)).await
    }

    /// `DELETE` an API path with a JSON body and decode the JSON answer.
    pub async fn delete_with<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T> {
        self.json(Method::DELETE, path, &[], Some(body)).await
    }

    /// `DELETE` an API path and decode the JSON answer.
    pub async fn delete<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.json(Method::DELETE, path, &[], None::<&()>).await
    }

    /// `POST` a JSON body whose JSON answer says nothing of use.
    pub(crate) async fn post_ok<B: Serialize + ?Sized>(&self, path: &str, body: &B) -> Result<()> {
        self.post::<_, IgnoredAny>(path, body).await.map(drop)
    }

    pub(crate) async fn put_ok<B: Serialize + ?Sized>(&self, path: &str, body: &B) -> Result<()> {
        self.put::<_, IgnoredAny>(path, body).await.map(drop)
    }

    /// [`Self::post_ok`] as a `DELETE` without a body.
    pub(crate) async fn delete_ok(&self, path: &str) -> Result<()> {
        self.delete::<IgnoredAny>(path).await.map(drop)
    }

    async fn json<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<&B>,
    ) -> Result<T> {
        self.json_at(method, self.api_url(path)?, query, body, &[])
            .await
    }

    /// Sends JSON to any URL on the server and decodes the JSON answer.
    pub(crate) async fn json_at<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        method: Method,
        url: Url,
        query: &[(&str, String)],
        body: Option<&B>,
        headers: &[(header::HeaderName, String)],
    ) -> Result<T> {
        let body = body.map(encode).transpose()?;
        decode(self.send_to(method, url, query, body, headers).await?).await
    }

    /// `POST` a JSON body and decode the JSON answer; `None` for an answer
    /// with no body.
    pub(crate) async fn post_maybe<B: Serialize + ?Sized, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<Option<T>> {
        let response = self
            .send(Method::POST, path, &[], Some(encode(body)?))
            .await?;
        let bytes = response.bytes().await.map_err(ApiError::from_transport)?;
        if bytes.iter().all(u8::is_ascii_whitespace) {
            return Ok(None);
        }
        serde_json::from_slice(&bytes).map_err(|e| ApiError::Decode(e.to_string()))
    }

    /// `GET` a list, which the server answers as `null` when it is empty.
    pub(crate) async fn get_list<T: DeserializeOwned>(&self, path: &str) -> Result<Vec<T>> {
        self.query_list(path, &[]).await
    }

    /// [`Self::get_list`] with query parameters.
    pub(crate) async fn query_list<T: DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<Vec<T>> {
        let list: Option<Vec<T>> = self.get_query(path, query).await?;
        Ok(list.unwrap_or_default())
    }

    /// One page, counted from 0, of the list at `path` that `filters` narrow.
    pub(crate) async fn page_of<T: DeserializeOwned>(
        &self,
        path: &str,
        filters: &[(&str, &str)],
        page: u32,
        per_page: u32,
    ) -> Result<Vec<T>> {
        let query: Vec<(&str, String)> = filters
            .iter()
            .map(|(name, value)| (*name, (*value).to_owned()))
            .chain(crate::endpoints::paged(page, per_page))
            .collect();
        self.query_list(path, &query).await
    }

    /// Sends a request and returns the successful response, so callers can
    /// read headers (the login token comes back in `Token`). Retries a 429
    /// up to [`MAX_TRIES`] times in all, waiting for the reset the server
    /// names, or 1s and then 2s when it names none.
    pub async fn send(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<Vec<u8>>,
    ) -> Result<reqwest::Response> {
        self.send_with(method, path, query, body, &[]).await
    }

    /// `GET` raw bytes, such as an avatar or emoji image. With `etag`, sends
    /// `If-None-Match` and returns [`Fetched::NotModified`] on a 304.
    pub async fn get_bytes(&self, path: &str, etag: Option<&str>) -> Result<Fetched> {
        self.get_bytes_query(path, &[], etag).await
    }

    /// [`Client::get_bytes`] with query parameters.
    pub async fn get_bytes_query(
        &self,
        path: &str,
        query: &[(&str, String)],
        etag: Option<&str>,
    ) -> Result<Fetched> {
        self.get_bytes_capped(path, query, etag, u64::MAX).await
    }

    /// [`Client::get_bytes_query`] that gives up past `max` bytes: read in
    /// chunks, so a server that sends more than it said (or a gzip body
    /// that inflates) can't fill memory.
    pub async fn get_bytes_capped(
        &self,
        path: &str,
        query: &[(&str, String)],
        etag: Option<&str>,
        max: u64,
    ) -> Result<Fetched> {
        crate::rt::assert_off_ui_thread("fetching image or file bytes");
        let headers: Vec<(header::HeaderName, String)> = etag
            .map(|etag| (header::IF_NONE_MATCH, etag.to_string()))
            .into_iter()
            .collect();
        let response = self
            .send_with(Method::GET, path, query, None, &headers)
            .await?;
        if response.status() == StatusCode::NOT_MODIFIED {
            return Ok(Fetched::NotModified);
        }
        let etag = text(response.headers(), "etag");
        let content_type = text(response.headers(), "content-type");
        let bytes = read_capped(response, max, "response too large").await?;
        Ok(Fetched::Fresh {
            bytes,
            etag,
            content_type,
        })
    }

    /// [`Client::get_bytes`] for a file of any size, which gets
    /// [`UPLOAD_TIMEOUT`] where other requests get half a minute for the
    /// whole answer: in a browser that limit covers the body too, so a file
    /// that took longer to arrive failed as "something Matty couldn't read".
    pub async fn get_bytes_long(&self, path: &str) -> Result<Fetched> {
        crate::rt::assert_off_ui_thread("fetching a file");
        let response = self.send_once(self.http().get(self.api_url(path)?)).await?;
        let etag = text(response.headers(), "etag");
        let content_type = text(response.headers(), "content-type");
        let bytes = read_capped(response, u64::MAX, "response too large").await?;
        Ok(Fetched::Fresh {
            bytes,
            etag,
            content_type,
        })
    }

    /// `GET url` on an outside host, for an image the server does not
    /// proxy: no session token, only `http` and `https`, an `image/*`,
    /// untyped or octet-stream answer of at most [`MAX_OUTSIDE_IMAGE`]
    /// bytes. Redirects to other hosts are followed, as a browser would
    /// (Figma's preview images redirect to S3, #756): no token goes with
    /// these requests. None goes to a private network, except to the server's
    /// own host.
    pub async fn outside_image(&self, url: &str) -> Result<Fetched> {
        self.outside(url, false).await
    }

    /// [`Client::outside_image`], for an image nobody asked to see: it and
    /// what it redirects to come from this server or a public address, never
    /// from this device or its own network. In the browser that is up to the
    /// browser.
    pub async fn public_image(&self, url: &str) -> Result<Fetched> {
        self.outside(url, true).await
    }

    /// What sends a request for `url` to a public address.
    #[cfg(not(target_family = "wasm"))]
    fn public_http(&self, url: &Url) -> Result<reqwest::Client> {
        if self.is_on_server(url) {
            return Ok(self.http());
        }
        crate::public::check(url, None)?;
        public_client(None)
    }

    #[cfg(target_family = "wasm")]
    fn public_http(&self, _: &Url) -> Result<reqwest::Client> {
        Ok(self.http())
    }

    /// Whether `url` is one of this server's own.
    pub(crate) fn is_on_server(&self, url: &Url) -> bool {
        url.as_str().starts_with(self.base.as_str())
    }

    async fn outside(&self, url: &str, public_only: bool) -> Result<Fetched> {
        let mut parsed = Url::parse(url).map_err(|e| ApiError::InvalidUrl(e.to_string()))?;
        let mut hops = 0;
        let response = loop {
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(ApiError::InvalidUrl(format!("not a web link: {parsed}")));
            }
            let http = if public_only {
                self.public_http(&parsed)?
            } else {
                #[cfg(not(target_family = "wasm"))]
                crate::public::check(&parsed, Some(&self.base))?;
                self.pool.borrow().outside.clone()
            };
            let mut request = http.get(parsed.clone());
            if self.is_on_server(&parsed) {
                request = self.preauthorized(request);
            }
            let response = request.send().await.map_err(ApiError::from_transport)?;
            match Self::checked(response).await {
                Err(ApiError::Redirected { location }) if hops < MAX_REDIRECTS => {
                    parsed = parsed
                        .join(&location)
                        .map_err(|e| ApiError::InvalidUrl(e.to_string()))?;
                    hops += 1;
                }
                checked => break checked?,
            }
        };
        image_body(response).await
    }

    pub(crate) async fn send_with(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, String)],
        body: Option<Vec<u8>>,
        extra_headers: &[(header::HeaderName, String)],
    ) -> Result<reqwest::Response> {
        let url = self.api_url(path)?;
        self.send_to(method, url, query, body, extra_headers).await
    }

    /// The URL for a plugin's path such as
    /// `com.mattermost.apps/api/v1/bindings`, outside API v4.
    pub fn plugin_url(&self, path: &str) -> Result<Url> {
        self.base
            .join("plugins/")
            .and_then(|plugins| plugins.join(path.trim_start_matches('/')))
            .map_err(|e| ApiError::InvalidUrl(e.to_string()))
    }

    pub(crate) async fn send_to(
        &self,
        method: Method,
        url: Url,
        query: &[(&str, String)],
        body: Option<Vec<u8>>,
        extra_headers: &[(header::HeaderName, String)],
    ) -> Result<reqwest::Response> {
        let mut attempt = 0;
        let mut current = self.pool.subscribe();
        let mut moved = false;
        loop {
            let pool = current.borrow_and_update().clone();
            let request = without_cookies(pool.http.request(method.clone(), url.clone()));
            let mut request = self
                .preauthorized(request)
                .header(header::ACCEPT, "application/json")
                .header("X-Requested-With", "XMLHttpRequest");
            if !query.is_empty() {
                request = request.query(query);
            }
            #[cfg(target_family = "wasm")]
            {
                request = request.timeout(TIMEOUT);
            }
            if let Some(token) = &self.token {
                request = request.bearer_auth(&token.0);
            }
            for (name, value) in extra_headers {
                request = request.header(name, value);
            }
            if let Some(body) = &body {
                request = request
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(body.clone());
            }
            let sent = async {
                let _turn = if moved {
                    let turn = crate::rt::timeout(FIRST_FOR, pool.first.acquire());
                    turn.await.ok()
                } else {
                    None
                };
                let response = request.send().await;
                pool.first.close();
                response
            };
            let response = tokio::select! {
                biased;
                response = sent => response.map_err(ApiError::from_transport)?,
                // See `fresh_connections`. Only a GET is safe to ask twice.
                Ok(()) = current.changed(), if method == Method::GET => {
                    moved = true;
                    continue;
                }
            };
            attempt += 1;
            let status = response.status();
            if status == StatusCode::TOO_MANY_REQUESTS {
                if attempt >= MAX_TRIES {
                    return Err(ApiError::RateLimited);
                }
                self.sleeper
                    .sleep(backoff(attempt, response.headers()))
                    .await;
                continue;
            }
            return self.checked_signed_in(response).await;
        }
    }

    /// The response if it succeeded (or is a 304), otherwise its error.
    pub(crate) async fn checked(response: reqwest::Response) -> Result<reqwest::Response> {
        let status = response.status();
        if status.is_success() || status == StatusCode::NOT_MODIFIED {
            return Ok(response);
        }
        if status.is_redirection() {
            let location = text(response.headers(), "location").unwrap_or_default();
            return Err(ApiError::Redirected { location });
        }
        if wants_preauth(status, response.headers()) {
            return Err(ApiError::PreauthRequired);
        }
        let request_id = text(response.headers(), "x-request-id");
        let bytes = response.bytes().await.unwrap_or_default();
        Err(ApiError::from_response(status, request_id, &bytes))
    }

    /// `GET path` once, allowing [`UPLOAD_TIMEOUT`] for the whole body, for
    /// a file read as it streams in.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) async fn send_long_get(&self, path: &str) -> Result<reqwest::Response> {
        self.send_once(self.http().get(self.api_url(path)?)).await
    }

    /// Sends a multipart form once: a streamed body cannot be replayed, so a
    /// 429 is [`ApiError::RateLimited`] at once. Allows [`UPLOAD_TIMEOUT`].
    pub(crate) async fn send_multipart(
        &self,
        path: &str,
        form: reqwest::multipart::Form,
    ) -> Result<reqwest::Response> {
        let request = self.http().post(self.api_url(path)?);
        self.send_once(
            request
                .header(header::ACCEPT, "application/json")
                .multipart(form),
        )
        .await
    }

    /// `POST`s an image file as the form field `image`.
    pub(crate) async fn send_image(
        &self,
        path: &str,
        bytes: Vec<u8>,
        file_name: String,
    ) -> Result<()> {
        let image = reqwest::multipart::Part::bytes(bytes).file_name(file_name);
        let form = reqwest::multipart::Form::new().part("image", image);
        self.send_multipart(path, form).await.map(drop)
    }

    async fn send_once(&self, request: reqwest::RequestBuilder) -> Result<reqwest::Response> {
        let mut request = self
            .preauthorized(without_cookies(request))
            .header("X-Requested-With", "XMLHttpRequest")
            .timeout(UPLOAD_TIMEOUT);
        if let Some(token) = &self.token {
            request = request.bearer_auth(&token.0);
        }
        let response = request.send().await.map_err(ApiError::from_transport)?;
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            return Err(ApiError::RateLimited);
        }
        self.checked_signed_in(response).await
    }
}

/// A header's value, when it is there and is text.
/// The body of `response`, refused past `max` bytes: by its length first,
/// then in chunks as it arrives, since a gzip answer has no length to check
/// and a few kilobytes of it can inflate to gigabytes.
/// What is at the https address `url`, of at most `max` bytes. For what Matty
/// itself publishes: nothing about the user or their servers goes with it.
#[cfg(not(target_family = "wasm"))]
pub async fn download(url: &str, max: u64) -> Result<Bytes> {
    let http = http_builder()?
        .https_only(true)
        .build()
        .map_err(ApiError::from_transport)?;
    let response = http
        .get(url)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(ApiError::from_transport)?;
    read_capped(response, max, "download too large").await
}

async fn read_capped(response: reqwest::Response, max: u64, refusal: &str) -> Result<Bytes> {
    let too_large = || ApiError::Decode(refusal.to_owned());
    if response.content_length().is_some_and(|length| length > max) {
        return Err(too_large());
    }
    #[cfg(not(target_family = "wasm"))]
    let bytes = {
        let mut response = response;
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(ApiError::from_transport)? {
            if (bytes.len() + chunk.len()) as u64 > max {
                return Err(too_large());
            }
            bytes.extend_from_slice(&chunk);
        }
        Bytes::from(bytes)
    };
    #[cfg(target_family = "wasm")]
    let bytes = response.bytes().await.map_err(ApiError::from_transport)?;
    if bytes.len() as u64 > max {
        return Err(too_large());
    }
    Ok(bytes)
}

fn text(headers: &header::HeaderMap, name: &str) -> Option<String> {
    headers.get(name)?.to_str().ok().map(str::to_owned)
}

pub(crate) fn encode(body: &(impl Serialize + ?Sized)) -> Result<Vec<u8>> {
    serde_json::to_vec(body).map_err(|e| ApiError::Decode(e.to_string()))
}

/// The JSON in an answer.
pub(crate) async fn decode<T: DeserializeOwned>(response: reqwest::Response) -> Result<T> {
    let bytes = response.bytes().await.map_err(ApiError::from_transport)?;
    serde_json::from_slice(&bytes).map_err(|e| ApiError::Decode(e.to_string()))
}

/// Keeps the browser's cookies off a request. When Matty is hosted at
/// Mattermost's own address, the browser would otherwise add the session
/// cookie of Mattermost's web app, which the server puts before the
/// `Authorization` header: Matty would act as that session, and signing out
/// of Matty would end it. Off the web there are no cookies.
fn without_cookies(request: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    #[cfg(target_family = "wasm")]
    let request = request.fetch_credentials_omit();
    request
}

fn backoff(attempt: u32, headers: &header::HeaderMap) -> Duration {
    let named = ["x-ratelimit-reset", "retry-after"]
        .iter()
        .find_map(|name| text(headers, name)?.trim().parse::<u64>().ok());
    let wait = match named {
        Some(seconds) => Duration::from_secs(seconds.max(1)),
        None => Duration::from_secs(1 << (attempt - 1)),
    };
    wait.min(MAX_BACKOFF)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_urls_get_a_scheme_and_a_trailing_slash() {
        let client = Client::new("chat.example.com").unwrap();
        assert_eq!(client.base_url().as_str(), "https://chat.example.com/");
        let client = Client::new("http://localhost:8065/mattermost?x=1").unwrap();
        assert_eq!(
            client.base_url().as_str(),
            "http://localhost:8065/mattermost/"
        );
        assert_eq!(
            client.api_url("users/me").unwrap().as_str(),
            "http://localhost:8065/mattermost/api/v4/users/me"
        );
        assert!(matches!(
            Client::new("ftp://x"),
            Err(ApiError::InvalidUrl(_))
        ));
        assert!(matches!(Client::new(""), Err(ApiError::InvalidUrl(_))));
    }

    #[test]
    fn redirects_stay_on_the_server_and_on_https() {
        let follows = |from: &str, to: &str| {
            stays_on_server(&Url::parse(from).unwrap(), &Url::parse(to).unwrap())
        };
        let from = "https://chat.example.com:8443/a";
        assert!(follows(from, "https://chat.example.com:8443/b"));
        assert!(!follows(from, "https://chat.example.com/b"));
        assert!(!follows(from, "https://elsewhere.example:8443/b"));
        assert!(!follows(from, "http://chat.example.com:8443/b"));
        assert!(follows("http://chat.example.com:8443/a", from));
    }

    #[test]
    fn debug_never_shows_the_token_or_the_secret() {
        let client = Client::new("https://chat.example.com")
            .unwrap()
            .with_preauth_secret("sekrit-proxy-456")
            .with_token("sekrit-token-123");
        let printed = format!("{client:?} {client:#?}");
        assert!(!printed.contains("sekrit"), "{printed}");
        assert!(printed.contains("[redacted]"));
    }

    #[test]
    fn backoff_prefers_the_server_reset() {
        let headers = |named: &[(&'static str, &str)]| {
            let named = named.iter().map(|(name, value)| {
                let name = header::HeaderName::from_static(name);
                (name, value.parse().unwrap())
            });
            named.collect::<header::HeaderMap>()
        };
        let both = headers(&[("x-ratelimit-reset", "3"), ("retry-after", "5")]);
        assert_eq!(backoff(1, &both), Duration::from_secs(3));
        let later = headers(&[("retry-after", "5")]);
        assert_eq!(backoff(1, &later), Duration::from_secs(5));
        assert_eq!(backoff(1, &headers(&[])), Duration::from_secs(1));
        assert_eq!(backoff(2, &headers(&[])), Duration::from_secs(2));
        let huge = headers(&[("x-ratelimit-reset", "600")]);
        assert_eq!(backoff(1, &huge), MAX_BACKOFF);
    }
}
