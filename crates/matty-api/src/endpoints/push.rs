//! Notifications on a phone, passed on by Matty's own server plugin.
//! `docs/notifications.md` says how they get there.

use reqwest::Method;
use serde::de::IgnoredAny;
use serde::{Deserialize, Serialize};

use crate::{Client, Result};

/// The plugin's API, under `plugins/`.
const PLUGIN: &str = "dev.karyalabs.matty/api/v1";

/// A phone that takes the user's notifications while their session lasts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct PushDevice {
    /// `apple` or `android`.
    pub platform: String,
    /// Which app it is, as Apple and Google know it.
    pub app: String,
    /// What the server seals with, for a relay in between that must not read
    /// along: 32 bytes in base64. Empty when the phone has none.
    pub key: String,
    /// Where Apple or Google finds the app on that phone.
    pub token: String,
    /// Whether `token` is for Apple's test service, as in development builds.
    pub sandbox: bool,
    /// Comes back with each notification: the app's own name for the account.
    pub account: String,
}

/// What the plugin says of itself.
#[derive(Deserialize)]
struct Status {
    /// Whether it can send to the app that asked.
    ready: bool,
}

impl Client {
    /// `GET plugins/dev.karyalabs.matty/api/v1/status`: whether this server
    /// passes notifications on to the app `app` on `platform` (`apple` or
    /// `android`). One without the plugin answers 404
    /// ([`ApiError::is_not_found`](crate::ApiError::is_not_found)).
    pub async fn push_ready(&self, platform: &str, app: &str) -> Result<bool> {
        let url = self.plugin_url(&format!("{PLUGIN}/status"))?;
        let query = [("platform", platform.to_owned()), ("app", app.to_owned())];
        let status: Status = self
            .json_at(Method::GET, url, &query, None::<&()>, &[])
            .await?;
        Ok(status.ready)
    }

    /// `PUT plugins/dev.karyalabs.matty/api/v1/device`: sends the session's
    /// notifications to `device`, in place of the one it had.
    pub async fn set_push_device(&self, device: &PushDevice) -> Result<()> {
        let url = self.plugin_url(&format!("{PLUGIN}/device"))?;
        self.json_at::<_, IgnoredAny>(Method::PUT, url, &[], Some(device), &[])
            .await
            .map(drop)
    }
}
