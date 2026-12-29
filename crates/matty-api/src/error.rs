//! Errors from the Mattermost API, mapped so the UI can say something specific.

use reqwest::StatusCode;
use serde::Deserialize;

/// What a request comes back with.
pub type Result<T, E = ApiError> = std::result::Result<T, E>;

/// Everything a request can fail with.
#[derive(Debug, thiserror::Error, PartialEq)]
pub enum ApiError {
    /// The server answered with an error body (`{"id", "message", ...}`).
    #[error("{message} ({id}, HTTP {status})")]
    Server {
        /// HTTP status.
        status: u16,
        /// Mattermost's error id, such as `api.user.login.invalid_credentials`.
        id: String,
        /// The server's human-readable message.
        message: String,
        /// `request_id` from the body or the `X-Request-Id` header, for support.
        request_id: Option<String>,
    },
    /// The account needs a multi-factor code, or the code was wrong.
    #[error("enter the code from your authenticator app")]
    MfaRequired,
    /// A proxy in front of the server wants an authentication secret, or a
    /// different one, see `Client::with_preauth_secret`. It says nothing
    /// about the session.
    #[error("the server wants an authentication secret, or a different one")]
    PreauthRequired,
    /// The server kept answering 429 after the retries ran out.
    #[error("the server is rate limiting requests; try again in a moment")]
    RateLimited,
    /// The TLS handshake failed, usually because of the server's certificate.
    #[error("{0}")]
    Tls(String),
    /// The request timed out.
    #[error("the server did not answer in time")]
    Timeout,
    /// The server could not be reached.
    #[error("could not reach the server: {0}")]
    Network(String),
    /// The response was not the JSON Matty expected.
    #[error("unexpected response from the server: {0}")]
    Decode(String),
    /// The server redirected to another host, which Matty never follows, so
    /// a session token or a request never leaves the server it was meant for.
    /// The image proxy answers this way when the server's proxy is off.
    #[error("the server redirected to another host: {location}")]
    Redirected {
        /// The `Location` the server named.
        location: String,
    },
    /// The URL Matty was given is not usable.
    #[error("invalid server URL: {0}")]
    InvalidUrl(String),
    /// Writing what the server sent failed on this computer, such as a
    /// download whose folder is full or read-only.
    #[error("{0}")]
    Io(String),
    /// A file to upload could not be opened on this computer.
    #[error("{0}")]
    Unreadable(String),
}

#[derive(Default, Deserialize)]
struct ErrorBody {
    id: Option<String>,
    message: Option<String>,
    request_id: Option<String>,
}

impl ApiError {
    /// Builds an error from a non-success response body.
    pub(crate) fn from_response(
        status: StatusCode,
        header_request_id: Option<String>,
        body: &[u8],
    ) -> Self {
        let parsed: ErrorBody = serde_json::from_slice(body).unwrap_or_default();
        ApiError::Server {
            status: status.as_u16(),
            id: parsed.id.unwrap_or_default(),
            message: parsed
                .message
                .unwrap_or_else(|| status.canonical_reason().unwrap_or("error").to_string()),
            request_id: parsed
                .request_id
                .filter(|id| !id.is_empty())
                .or(header_request_id),
        }
    }

    /// The Mattermost error id, when the server sent one.
    pub fn id(&self) -> Option<&str> {
        match self {
            ApiError::Server { id, .. } if !id.is_empty() => Some(id),
            _ => None,
        }
    }

    /// Whether the server answered 404: the thing, or the plugin serving
    /// it, is not there.
    pub fn is_not_found(&self) -> bool {
        matches!(self, ApiError::Server { status: 404, .. })
    }

    /// Whether the server answered 403: the user may not do that.
    pub fn is_forbidden(&self) -> bool {
        matches!(self, ApiError::Server { status: 403, .. })
    }

    /// Why it failed, in one or two plain sentences for the person who
    /// asked: no error ids, status codes or transport words. The full error
    /// ([`Display`](std::fmt::Display)) is for the log.
    pub fn user_reason(&self) -> String {
        match self {
            ApiError::Server { id, .. }
                if id == "api.post.create_post.can_not_post_to_deleted.error" =>
            {
                "This channel is archived.".into()
            }
            ApiError::Server { id, .. }
                if matches!(
                    id.as_str(),
                    "model.post.is_valid.msg.app_error"
                        | "model.post.is_valid.message_length.app_error"
                ) =>
            {
                "The message is too long for this server.".into()
            }
            ApiError::Server { status: 403, .. } => "You don't have permission to do that.".into(),
            ApiError::Server { status: 404, .. } => "It's no longer there.".into(),
            ApiError::Server { status: 413, .. } => "The file is too big for this server.".into(),
            ApiError::Server { status: 429, .. } | ApiError::RateLimited => {
                "The server is busy. Wait a moment and try again.".into()
            }
            // 501 is how Mattermost says a feature is off, in its own words.
            ApiError::Server { status, .. } if *status >= 500 && *status != 501 => {
                "The server had a problem. Try again in a minute.".into()
            }
            ApiError::Server {
                status, message, ..
            } => {
                let message = message.trim();
                // Without a Mattermost error the message is only the
                // status's name, as `from_response` fills it in.
                let bare = StatusCode::from_u16(*status)
                    .ok()
                    .and_then(|status| status.canonical_reason())
                    .is_some_and(|name| name == message);
                // A plugin's own failure, a proxy's page: not for reading.
                let raw = message.contains("://")
                    || message.contains('<')
                    || message.chars().count() > 200;
                if message.is_empty() || bare || raw {
                    "The server refused it.".into()
                } else if message.ends_with(['.', '!', '?']) {
                    message.to_owned()
                } else {
                    format!("{message}.")
                }
            }
            ApiError::Timeout | ApiError::Network(_) => {
                "Check your connection and try again.".into()
            }
            ApiError::Decode(_) | ApiError::Redirected { .. } => {
                "The server sent something Matty couldn't read.".into()
            }
            ApiError::MfaRequired => "Enter the code from your authenticator app.".into(),
            ApiError::PreauthRequired => {
                "This server needs an authentication secret, or a different one.".into()
            }
            ApiError::Tls(text) => text.clone(),
            ApiError::InvalidUrl(_) => "That does not look like a server address.".into(),
            ApiError::Io(_) => {
                "Check that the folder has room and that Matty may write to it.".into()
            }
            ApiError::Unreadable(_) => "Matty couldn't read the file.".into(),
        }
    }

    /// Whether the server refused the session, which ended or was revoked.
    pub fn session_over(&self) -> bool {
        matches!(self, ApiError::Server { status: 401, id, .. }
            if id == crate::client::SESSION_EXPIRED)
    }

    /// Maps a transport error, pulling out certificate problems.
    pub(crate) fn from_transport(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            return ApiError::Timeout;
        }
        if let Some(tls) = tls_cause(&error) {
            return ApiError::Tls(tls);
        }
        if error.is_decode() {
            return ApiError::Decode(error.to_string());
        }
        ApiError::Network(chain(&error))
    }
}

fn chain(error: &(dyn std::error::Error + 'static)) -> String {
    let mut text = error.to_string();
    let mut source = error.source();
    while let Some(cause) = source {
        text.push_str(": ");
        text.push_str(&cause.to_string());
        source = cause.source();
    }
    text
}

/// The browser does not say why a connection failed.
#[cfg(target_family = "wasm")]
pub(crate) fn tls_cause(_: &(dyn std::error::Error + 'static)) -> Option<String> {
    None
}

/// Finds a rustls error anywhere in the cause chain and words it for a person.
///
/// `std::io::Error::source` skips the error it wraps, and hyper nests one
/// `io::Error` inside another, so wrapped errors are followed with `get_ref`.
#[cfg(not(target_family = "wasm"))]
pub(crate) fn tls_cause(error: &(dyn std::error::Error + 'static)) -> Option<String> {
    let mut source: Option<&(dyn std::error::Error + 'static)> = Some(error);
    while let Some(cause) = source {
        if let Some(rustls) = cause.downcast_ref::<rustls::Error>() {
            return Some(describe_tls(rustls));
        }
        source = match cause
            .downcast_ref::<std::io::Error>()
            .and_then(|io| io.get_ref())
        {
            Some(inner) => Some(inner as &(dyn std::error::Error + 'static)),
            None => cause.source(),
        };
    }
    None
}

#[cfg(not(target_family = "wasm"))]
fn describe_tls(error: &rustls::Error) -> String {
    use rustls::{CertificateError, Error};
    match error {
        Error::InvalidCertificate(CertificateError::UnknownIssuer) => {
            "The server's certificate is not issued by an authority this device trusts. If your organization uses its own certificate authority, install that on this device.".into()
        }
        Error::InvalidCertificate(CertificateError::Expired | CertificateError::ExpiredContext { .. }) => {
            "The server's certificate has expired. Ask the server's administrator to renew it.".into()
        }
        Error::InvalidCertificate(
            CertificateError::NotValidForName | CertificateError::NotValidForNameContext { .. },
        ) => "The server's certificate is for a different address. Check the server URL.".into(),
        Error::InvalidCertificate(_) => {
            "Matty couldn't verify this server's certificate. Ask its administrator to check it.".into()
        }
        _ => {
            "Couldn't make a secure connection to this server. Ask its administrator to check its HTTPS settings.".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_body_that_is_not_json_still_gives_a_status() {
        let error =
            ApiError::from_response(StatusCode::BAD_GATEWAY, Some("req-1".into()), b"<html>");
        assert_eq!(
            error,
            ApiError::Server {
                status: 502,
                id: String::new(),
                message: "Bad Gateway".into(),
                request_id: Some("req-1".into()),
            }
        );
        assert_eq!(error.id(), None);
    }

    #[test]
    fn every_failure_has_a_plain_reason() {
        let server = |status: u16, id: &str, message: &str| ApiError::Server {
            status,
            id: id.into(),
            message: message.into(),
            request_id: Some("req-1".into()),
        };
        let permission = "You don't have permission to do that.";
        let busy = "The server is busy. Wait a moment and try again.";
        let problem = "The server had a problem. Try again in a minute.";
        let connection = "Check your connection and try again.";
        let unreadable = "The server sent something Matty couldn't read.";
        for (error, reason) in [
            (
                server(403, "api.context.permissions.app_error", "x"),
                permission,
            ),
            (
                server(404, "app.post.get.app_error", "x"),
                "It's no longer there.",
            ),
            (server(413, "", "x"), "The file is too big for this server."),
            (server(429, "", "x"), busy),
            (ApiError::RateLimited, busy),
            (server(500, "app.post.save.app_error", "x"), problem),
            (server(502, "", "Bad Gateway"), problem),
            (server(503, "", "x"), problem),
            (ApiError::Timeout, connection),
            (ApiError::Network("dns error".into()), connection),
            (ApiError::Decode("expected value".into()), unreadable),
            (
                ApiError::PreauthRequired,
                "This server needs an authentication secret, or a different one.",
            ),
            (
                ApiError::Redirected {
                    location: "https://x".into(),
                },
                unreadable,
            ),
            // The server's own words, without the id and status.
            (server(400, "a.b", "Name is taken."), "Name is taken."),
            (server(401, "a.b", "Wrong code"), "Wrong code."),
            (
                server(501, "a.b", "Public links have been disabled."),
                "Public links have been disabled.",
            ),
            (server(400, "", "Bad Request"), "The server refused it."),
            (server(400, "a.b", " "), "The server refused it."),
            (
                server(400, "a.b", "Post \"http://localhost:8065/x\": dial tcp"),
                "The server refused it.",
            ),
            // What stops a send has words of its own.
            (
                server(
                    400,
                    "api.post.create_post.can_not_post_to_deleted.error",
                    "Can not post to deleted channel.",
                ),
                "This channel is archived.",
            ),
            (
                server(
                    400,
                    "model.post.is_valid.message_length.app_error",
                    "Post Message property is longer than the maximum permitted length.",
                ),
                "The message is too long for this server.",
            ),
            (
                ApiError::Io("No space left on device (os error 28)".into()),
                "Check that the folder has room and that Matty may write to it.",
            ),
        ] {
            assert_eq!(error.user_reason(), reason, "{error:?}");
        }
    }
}
