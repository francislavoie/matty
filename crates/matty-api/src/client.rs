//! The HTTP core: base URL, session token, JSON helpers, error mapping and
//! rate-limit handling.

use std::{
    fmt,
    future::Future,
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};

use reqwest::{Method, StatusCode, header};
use serde::{
    Serialize,
    de::{DeserializeOwned, IgnoredAny},
};
use url::Url;

use crate::{ApiError, Result};

/// Tries per request when the server answers 429, including the first.
pub const MAX_TRIES: u32 = 3;
/// The longest Matty waits before retrying a rate-limited request.
const MAX_BACKOFF: Duration = Duration::from_secs(30);
const TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(not(target_family = "wasm"))]
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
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

/// The last `X-RateLimit-*` values the server sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RateLimit {
    /// Requests per second the server allows.
    pub limit: Option<u32>,
    /// Requests left in the current window.
    pub remaining: Option<u32>,
    /// Seconds until the window resets.
    pub reset: Option<u64>,
}

impl RateLimit {
    fn from_headers(headers: &header::HeaderMap) -> Option<Self> {
        let number = |name| text(headers, name)?.trim().parse::<u64>().ok();
        let limit = number("x-ratelimit-limit");
        let remaining = number("x-ratelimit-remaining");
        let reset = number("x-ratelimit-reset");
        (limit.is_some() || remaining.is_some() || reset.is_some()).then(|| RateLimit {
            limit: limit.and_then(|n| u32::try_from(n).ok()),
            remaining: remaining.and_then(|n| u32::try_from(n).ok()),
            reset,
        })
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

/// Configures a [`Client`].
pub struct ClientBuilder {
    base: String,
    token: Option<String>,
    sleeper: Arc<dyn Sleeper>,
    timeout: Duration,
}

// The platform token of the user agent, as a browser on it writes it.
#[cfg(target_os = "macos")]
macro_rules! platform {
    () => {
        "Macintosh; Intel Mac OS X 10_15_7"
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
/// as "Linux" or "Mac OS" rather than an unknown device (#979).
pub const USER_AGENT: &str = concat!(
    "Mozilla/5.0 (",
    platform!(),
    ") Matty/",
    env!("CARGO_PKG_VERSION")
);

impl ClientBuilder {
    /// Uses `token` as the session token.
    pub fn token(mut self, token: impl Into<String>) -> Self {
        self.token = Some(token.into());
        self
    }

    /// Replaces how the client waits between retries.
    pub fn sleeper(mut self, sleeper: impl Sleeper) -> Self {
        self.sleeper = Arc::new(sleeper);
        self
    }

    /// Overrides the per-request timeout (30 seconds by default).
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = timeout;
        self
    }

    /// Builds the client. The URL may omit the scheme, in which case
    /// `https://` is assumed (PLAN §4.5).
    pub fn build(self) -> Result<Client> {
        let base = normalize_base(&self.base)?;
        #[cfg(not(target_family = "wasm"))]
        let http = reqwest::Client::builder()
            .user_agent(USER_AGENT)
            .timeout(self.timeout)
            .connect_timeout(CONNECT_TIMEOUT)
            .redirect(same_host_redirects())
            .tls_backend_preconfigured(crate::tls::client_config(crate::tls::HTTP_ALPN)?)
            .build()
            .map_err(ApiError::from_transport)?;
        // The browser owns TLS and redirects on the web (a fetch drops the
        // `Authorization` header on a redirect to another origin), and the
        // timeout goes on each request.
        #[cfg(target_family = "wasm")]
        let http = reqwest::Client::builder()
            .build()
            .map_err(ApiError::from_transport)?;
        Ok(Client {
            http,
            base,
            token: self.token.map(Token),
            sleeper: self.sleeper,
            rate_limit: Arc::new(Mutex::new(RateLimit::default())),
            expired: None,
            connection_id: None,
            #[cfg(target_family = "wasm")]
            timeout: self.timeout,
        })
    }
}

/// Follows a redirect only to the host (and port) it came from: the session
/// token and requests stay on the server. Another host's redirect comes back
/// as the 3xx response, which [`Client::send`] turns into
/// [`ApiError::Redirected`].
#[cfg(not(target_family = "wasm"))]
fn same_host_redirects() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let same = attempt.previous().first().is_some_and(|first| {
            first.host_str() == attempt.url().host_str()
                && first.port_or_known_default() == attempt.url().port_or_known_default()
        });
        if same && attempt.previous().len() <= MAX_REDIRECTS {
            attempt.follow()
        } else {
            attempt.stop()
        }
    })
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
        bytes: Vec<u8>,
        /// The `ETag` to send next time.
        etag: Option<String>,
        /// The `Content-Type`.
        content_type: Option<String>,
    },
}

/// The largest outside image [`Client::outside_image`] takes, in bytes.
pub const MAX_OUTSIDE_IMAGE: u64 = 20 * 1024 * 1024;

/// The most a file fetched into memory ([`Client::file`]) may be, whatever
/// size the server reports for it.
pub const MAX_FETCHED_FILE: u64 = 256 * 1024 * 1024;

/// A Mattermost REST v4 client for one server and, optionally, one session.
#[derive(Clone)]
pub struct Client {
    pub(crate) http: reqwest::Client,
    base: Url,
    token: Option<Token>,
    sleeper: Arc<dyn Sleeper>,
    rate_limit: Arc<Mutex<RateLimit>>,
    /// Called when the server says the session is over, see
    /// [`Client::on_session_expired`].
    expired: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The WebSocket's id for this session, see [`Client::with_connection_id`].
    connection_id: Option<Arc<str>>,
    #[cfg(target_family = "wasm")]
    timeout: Duration,
}

/// The error id Mattermost gives a request whose session was revoked or
/// ran out.
const SESSION_EXPIRED: &str = "api.context.session_expired.app_error";

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Client")
            .field("base", &self.base.as_str())
            .field("token", &self.token)
            .finish_non_exhaustive()
    }
}

impl Client {
    /// Starts configuring a client for the server at `base_url`.
    pub fn builder(base_url: impl Into<String>) -> ClientBuilder {
        ClientBuilder {
            base: base_url.into(),
            token: None,
            sleeper: Arc::new(TokioSleeper),
            timeout: TIMEOUT,
        }
    }

    /// A client for `base_url` with default settings and no session.
    pub fn new(base_url: impl Into<String>) -> Result<Self> {
        Self::builder(base_url).build()
    }

    /// The same client, signed in with `token`.
    pub fn with_token(&self, token: impl Into<String>) -> Self {
        Self {
            token: Some(Token(token.into())),
            ..self.clone()
        }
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
        if let (
            Some(hook),
            Some(_),
            Err(ApiError::Server {
                status: 401, id, ..
            }),
        ) = (&self.expired, &self.token, &result)
            && id == SESSION_EXPIRED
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

    /// Whether the client carries a session token.
    pub fn is_signed_in(&self) -> bool {
        self.token.is_some()
    }

    /// The last rate-limit headers the server sent.
    pub fn rate_limit(&self) -> RateLimit {
        *self
            .rate_limit
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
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

    /// [`Self::post_ok`] as a `PUT`.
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

    /// `GET url` on an outside host, for an image the server does not
    /// proxy: no session token, only `http` and `https`, an `image/*`,
    /// untyped or octet-stream answer of at most [`MAX_OUTSIDE_IMAGE`]
    /// bytes. Redirects to other hosts are followed, as a browser would
    /// (Figma's preview images redirect to S3, #756): no token goes with
    /// these requests.
    pub async fn outside_image(&self, url: &str) -> Result<Fetched> {
        let mut parsed = Url::parse(url).map_err(|e| ApiError::InvalidUrl(e.to_string()))?;
        let mut hops = 0;
        let response = loop {
            if !matches!(parsed.scheme(), "http" | "https") {
                return Err(ApiError::InvalidUrl(format!("not a web link: {parsed}")));
            }
            let response = self
                .http
                .get(parsed.clone())
                .send()
                .await
                .map_err(ApiError::from_transport)?;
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

    async fn send_to(
        &self,
        method: Method,
        url: Url,
        query: &[(&str, String)],
        body: Option<Vec<u8>>,
        extra_headers: &[(header::HeaderName, String)],
    ) -> Result<reqwest::Response> {
        let mut attempt = 0;
        loop {
            attempt += 1;
            let mut request = without_cookies(self.http.request(method.clone(), url.clone()))
                .header(header::ACCEPT, "application/json")
                .header("X-Requested-With", "XMLHttpRequest");
            if !query.is_empty() {
                request = request.query(query);
            }
            #[cfg(target_family = "wasm")]
            {
                request = request.timeout(self.timeout);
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
            let response = request.send().await.map_err(ApiError::from_transport)?;
            let limit = self.note_rate_limit(&response);
            let status = response.status();
            if status == StatusCode::TOO_MANY_REQUESTS {
                if attempt >= MAX_TRIES {
                    return Err(ApiError::RateLimited);
                }
                self.sleeper
                    .sleep(backoff(attempt, limit, response.headers()))
                    .await;
                continue;
            }
            return self.checked_signed_in(response).await;
        }
    }

    fn note_rate_limit(&self, response: &reqwest::Response) -> Option<RateLimit> {
        let limit = RateLimit::from_headers(response.headers());
        if let Some(limit) = limit {
            *self.rate_limit.lock().unwrap_or_else(|p| p.into_inner()) = limit;
        }
        limit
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
        let request_id = text(response.headers(), "x-request-id");
        let bytes = response.bytes().await.unwrap_or_default();
        Err(ApiError::from_response(status, request_id, &bytes))
    }

    /// `GET path` once, allowing [`UPLOAD_TIMEOUT`] for the whole body, for
    /// a file read as it streams in.
    #[cfg(not(target_family = "wasm"))]
    pub(crate) async fn send_long_get(&self, path: &str) -> Result<reqwest::Response> {
        self.send_once(self.http.get(self.api_url(path)?)).await
    }

    /// Sends a multipart form once: a streamed body cannot be replayed, so a
    /// 429 is [`ApiError::RateLimited`] at once. Allows [`UPLOAD_TIMEOUT`].
    pub(crate) async fn send_multipart(
        &self,
        path: &str,
        form: reqwest::multipart::Form,
    ) -> Result<reqwest::Response> {
        let request = self.http.post(self.api_url(path)?);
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
        let mut request = without_cookies(request)
            .header("X-Requested-With", "XMLHttpRequest")
            .timeout(UPLOAD_TIMEOUT);
        if let Some(token) = &self.token {
            request = request.bearer_auth(&token.0);
        }
        let response = request.send().await.map_err(ApiError::from_transport)?;
        self.note_rate_limit(&response);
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
async fn read_capped(response: reqwest::Response, max: u64, refusal: &str) -> Result<Vec<u8>> {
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
        bytes
    };
    #[cfg(target_family = "wasm")]
    let bytes = response
        .bytes()
        .await
        .map_err(ApiError::from_transport)?
        .to_vec();
    if bytes.len() as u64 > max {
        return Err(too_large());
    }
    Ok(bytes)
}

fn text(headers: &header::HeaderMap, name: &str) -> Option<String> {
    headers.get(name)?.to_str().ok().map(str::to_owned)
}

/// A request body as JSON.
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

fn backoff(attempt: u32, limit: Option<RateLimit>, headers: &header::HeaderMap) -> Duration {
    let named = limit
        .and_then(|limit| limit.reset)
        .or_else(|| text(headers, "retry-after")?.trim().parse::<u64>().ok());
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
    fn debug_never_shows_the_token() {
        let client = Client::new("https://chat.example.com")
            .unwrap()
            .with_token("sekrit-token-123");
        let printed = format!("{client:?} {client:#?}");
        assert!(!printed.contains("sekrit-token-123"), "{printed}");
        assert!(printed.contains("[redacted]"));
    }

    #[test]
    fn backoff_prefers_the_server_reset() {
        let mut headers = header::HeaderMap::new();
        let limit = RateLimit {
            limit: Some(10),
            remaining: Some(0),
            reset: Some(3),
        };
        assert_eq!(backoff(1, Some(limit), &headers), Duration::from_secs(3));
        headers.insert(header::RETRY_AFTER, "5".parse().unwrap());
        assert_eq!(backoff(1, None, &headers), Duration::from_secs(5));
        let none = header::HeaderMap::new();
        assert_eq!(backoff(1, None, &none), Duration::from_secs(1));
        assert_eq!(backoff(2, None, &none), Duration::from_secs(2));
        let huge = RateLimit {
            reset: Some(600),
            ..limit
        };
        assert_eq!(backoff(1, Some(huge), &none), MAX_BACKOFF);
    }
}
