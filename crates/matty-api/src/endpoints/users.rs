//! Sign-in, sessions and the current user (PLAN §6.3 "Login details", §6.6).

use reqwest::Method;
use serde::Serialize;
use serde_json::{Value, json};

use crate::{
    ApiError, Client, Result,
    client::{decode, encode},
    models::{ProfileField, Session, TermsOfService, User, UserTermsOfService},
};

/// The error id Mattermost uses when an MFA code is required or wrong. Matty
/// detects MFA by this id, not by the HTTP status.
pub const MFA_REQUIRED_ID: &str = "mfa.validate_token.authenticate.app_error";

/// The error id Mattermost uses when the MFA code was checked and is wrong.
/// It also maps to [`ApiError::MfaRequired`]: the caller knows whether it
/// sent a code.
pub const MFA_BAD_CODE_ID: &str = "api.user.check_user_mfa.bad_code.app_error";

/// What to sign in with.
#[derive(Clone, Default)]
pub struct Credentials {
    /// Email or username.
    pub login_id: String,
    /// Password.
    pub password: String,
    /// The MFA code, once the server has asked for one.
    pub mfa_token: Option<String>,
    /// Sign in against AD/LDAP only.
    pub ldap_only: bool,
    /// A push-notification device, `<platform>:<token>` such as
    /// `apple:…` or `android_rn:…`. Leave it empty on desktop: servers from
    /// 12.0 refuse the sign-in when it is anything else.
    pub device_id: String,
}

impl std::fmt::Debug for Credentials {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Credentials")
            .field("login_id", &self.login_id)
            .field("password", &"[redacted]")
            .field("mfa_token", &self.mfa_token.as_ref().map(|_| "[redacted]"))
            .field("ldap_only", &self.ldap_only)
            .field("device_id", &self.device_id)
            .finish()
    }
}

#[derive(Serialize)]
struct LoginBody<'a> {
    login_id: &'a str,
    password: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    token: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    device_id: &'a str,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    ldap_only: bool,
}

/// A successful sign-in: a client that carries the new session, and the user.
#[derive(Debug)]
pub struct SignedIn {
    /// The same server, now with the session token.
    pub client: Client,
    /// The signed-in user.
    pub user: User,
}

endpoints! {
    /// `POST users/logout`: ends this client's session on the server.
    logout() -> () = post_ok("users/logout", &json!({}));

    /// `GET users/me`.
    me() -> User = get("users/me");

    /// `DELETE users/{user_id}/image`: goes back to the generated picture.
    reset_profile_image(user_id: &str) -> () = delete_ok("users/{user_id}/image");

    /// `GET users/{user_id}/sessions`.
    sessions(user_id: &str) -> Vec<Session> = get("users/{user_id}/sessions");

    /// `PUT users/{user_id}/active`: deactivates the account with
    /// `false`, which also ends its sessions.
    set_user_active(user_id: &str, active: bool) -> ()
        = put_ok("users/{user_id}/active", &json!({ "active": active }));

    /// `PUT users/{user_id}/password`.
    change_password(user_id: &str, current: &str, new: &str) -> ()
        = put_ok(
            "users/{user_id}/password",
            &json!({ "current_password": current, "new_password": new })
        );

    /// `POST users/{user_id}/mfa/generate`: a new secret for an
    /// authenticator app, which counts once [`Self::set_mfa`] confirms it.
    generate_mfa_secret(user_id: &str) -> MfaSecret
        = post("users/{user_id}/mfa/generate", &json!({}));

    /// `PUT users/{user_id}/mfa`: turns multi-factor authentication on
    /// with a `code` from the app, or off.
    set_mfa(user_id: &str, activate: bool, code: &str) -> ()
        = put_ok("users/{user_id}/mfa", &json!({ "activate": activate, "code": code }));

    /// `GET users/{user_id}/tokens`: the user's personal access tokens,
    /// without their secrets.
    access_tokens(user_id: &str) -> Vec<AccessToken>
        = get("users/{user_id}/tokens?page=0&per_page=200");

    /// `POST users/{user_id}/tokens`: a new personal access token. The
    /// answer is the only time the server shows its secret.
    create_access_token(user_id: &str, description: &str) -> AccessToken
        = post("users/{user_id}/tokens", &json!({ "description": description }));

    /// `POST users/tokens/revoke`: deletes a personal access token.
    revoke_access_token(token_id: &str) -> ()
        = post_ok("users/tokens/revoke", &json!({ "token_id": token_id }));

    /// `GET terms_of_service`: the server's custom terms of service.
    terms_of_service() -> TermsOfService = get("terms_of_service");

    /// `GET custom_profile_attributes/fields`: the profile attributes an
    /// admin defined (Enterprise).
    profile_fields() -> Vec<ProfileField> = get("custom_profile_attributes/fields");

    /// `GET users/{user_id}/custom_profile_attributes`: a user's profile
    /// attribute values by field id: text, an option id, or a list of them.
    profile_values(user_id: &str) -> std::collections::HashMap<String, Value>
        = get("users/{user_id}/custom_profile_attributes");

    /// `PATCH users/{user_id}/custom_profile_attributes`: sets the given
    /// attribute values by field id, leaving the others; answers with
    /// every value.
    set_profile_values(
        user_id: &str,
        values: &std::collections::HashMap<String, Value>
    ) -> std::collections::HashMap<String, Value>
        = patch("users/{user_id}/custom_profile_attributes", values);

    /// `POST users/{user_id}/terms_of_service`: accepts or declines the
    /// terms `terms_id`.
    answer_terms_of_service(user_id: &str, terms_id: &str, accepted: bool) -> ()
        = post_ok(
            "users/{user_id}/terms_of_service",
            &json!({ "serviceTermsId": terms_id, "accepted": accepted })
        );

    /// `GET users/{user_id}/oauth/apps/authorized`: the OAuth 2.0 apps the
    /// user let act for them.
    authorized_oauth_apps(user_id: &str) -> Vec<crate::models::OAuthApp>
        = get_list("users/{user_id}/oauth/apps/authorized");

    /// `POST users/{user_id}/sessions/revoke`.
    revoke_session(user_id: &str, session_id: &str) -> ()
        = post_ok("users/{user_id}/sessions/revoke", &json!({ "session_id": session_id }));
}

/// What [`ApiError::Decode`] holds when the sign-in was accepted but its
/// answer had no `Token` header. In a browser that is a server which allows
/// the page but does not expose the header to it (`CorsExposedHeaders`).
pub const NO_SESSION_TOKEN: &str = "the server did not return a session token";

impl Client {
    /// `POST users/login`. The session token comes back in the `Token` header.
    /// Returns [`ApiError::MfaRequired`] when the account needs an MFA code
    /// (call again with `mfa_token` set).
    pub async fn login(&self, credentials: &Credentials) -> Result<SignedIn> {
        let body = LoginBody {
            login_id: &credentials.login_id,
            password: &credentials.password,
            token: credentials.mfa_token.as_deref().unwrap_or(""),
            device_id: &credentials.device_id,
            ldap_only: credentials.ldap_only,
        };
        let body = encode(&body)?;
        self.sign_in("users/login", body).await
    }

    /// `POST users/login/desktop_token`: finishes SSO with the short-lived
    /// `server_token` from the `mattermost://` hand-off (PLAN §6.6).
    pub async fn login_desktop_token(
        &self,
        server_token: &str,
        device_id: &str,
    ) -> Result<SignedIn> {
        let body = json!({ "token": server_token, "device_id": device_id });
        self.sign_in("users/login/desktop_token", body.to_string().into_bytes())
            .await
    }

    /// Signs in with a personal access token: `with_token` plus `users/me`.
    pub async fn login_personal_access_token(&self, token: &str) -> Result<SignedIn> {
        let client = self.with_token(token);
        let user = client.me().await?;
        Ok(SignedIn { client, user })
    }

    async fn sign_in(&self, path: &str, body: Vec<u8>) -> Result<SignedIn> {
        let response = self
            .send(Method::POST, path, &[], Some(body))
            .await
            .map_err(mfa)?;
        let token = response
            .headers()
            .get("token")
            .and_then(|value| value.to_str().ok())
            .filter(|value| !value.is_empty())
            .map(str::to_string)
            .ok_or_else(|| ApiError::Decode(NO_SESSION_TOKEN.into()))?;
        let user: User = decode(response).await?;
        Ok(SignedIn {
            client: self.with_token(token),
            user,
        })
    }

    /// `POST users/{user_id}/image`: sets the user's profile picture from
    /// an image file (JPEG, PNG, GIF or BMP).
    pub async fn set_profile_image(
        &self,
        user_id: &str,
        bytes: Vec<u8>,
        file_name: String,
    ) -> Result<()> {
        self.send_image(&format!("users/{user_id}/image"), bytes, file_name)
            .await
    }

    /// `POST users/tokens/enable` or `users/tokens/disable`.
    pub async fn set_access_token_active(&self, token_id: &str, active: bool) -> Result<()> {
        let path = if active {
            "users/tokens/enable"
        } else {
            "users/tokens/disable"
        };
        self.post_ok(path, &json!({ "token_id": token_id })).await
    }

    /// `GET users/{user_id}/terms_of_service`: the terms the user last
    /// accepted; `None` when they never accepted any (404).
    pub async fn user_terms_of_service(&self, user_id: &str) -> Result<Option<UserTermsOfService>> {
        match self.get(&format!("users/{user_id}/terms_of_service")).await {
            Ok(accepted) => Ok(Some(accepted)),
            Err(error) if error.is_not_found() => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// `POST /oauth/deauthorize` (at the server's root, not API v4): takes
    /// back the user's permission for an OAuth 2.0 app, which also ends
    /// its access tokens.
    pub async fn deauthorize_oauth_app(&self, client_id: &str) -> Result<()> {
        let url = self
            .base_url()
            .join("oauth/deauthorize")
            .map_err(|e| ApiError::InvalidUrl(e.to_string()))?;
        let app = json!({ "client_id": client_id });
        self.json_at::<_, Value>(Method::POST, url, &[], Some(&app), &[])
            .await
            .map(drop)
    }
}

/// A personal access token, from `users/{user_id}/tokens`.
#[derive(Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub struct AccessToken {
    /// The token's id, which is not a secret.
    pub id: String,
    /// The secret itself: only in the answer that created it.
    pub token: String,
    /// What it is for, in the owner's words.
    pub description: String,
    /// Off tokens stay listed but sign nothing in.
    pub is_active: bool,
}

impl std::fmt::Debug for AccessToken {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AccessToken")
            .field("id", &self.id)
            .field("description", &self.description)
            .field("is_active", &self.is_active)
            .finish_non_exhaustive()
    }
}

/// A new multi-factor secret, from `POST users/{user_id}/mfa/generate`.
#[derive(Clone, Default, PartialEq, Eq, serde::Deserialize)]
#[serde(default)]
pub struct MfaSecret {
    /// The secret, in base32, for typing into an authenticator app.
    pub secret: String,
    /// The same secret as a QR code: a base64 PNG.
    pub qr_code: String,
}

impl std::fmt::Debug for MfaSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MfaSecret").finish_non_exhaustive()
    }
}

fn mfa(error: ApiError) -> ApiError {
    if matches!(error.id(), Some(MFA_REQUIRED_ID | MFA_BAD_CODE_ID)) {
        ApiError::MfaRequired
    } else {
        error
    }
}
