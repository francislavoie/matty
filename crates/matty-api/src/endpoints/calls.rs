//! Mattermost Calls' REST API, served by the `com.mattermost.calls` plugin.

use reqwest::Method;

use crate::{
    Client, Result,
    models::{CallsChannel, CallsConfig, CallsIceServer, CallsVersion},
};

/// The Calls plugin's API, under `plugins/`.
const CALLS: &str = "com.mattermost.calls";

impl Client {
    /// `GET version`. A server without Calls answers 404
    /// ([`crate::ApiError::is_not_found`]).
    pub async fn calls_version(&self) -> Result<CallsVersion> {
        self.calls_get("version", &[]).await
    }

    /// `GET config`.
    pub async fn calls_config(&self) -> Result<CallsConfig> {
        self.calls_get("config", &[]).await
    }

    /// `GET channels`: the user's channels with a call in progress or a
    /// setting of their own.
    pub async fn calls_channels(&self) -> Result<Vec<CallsChannel>> {
        let list: Option<Vec<CallsChannel>> = self
            .calls_get("channels", &[("mobilev2", "true".to_owned())])
            .await?;
        Ok(list.unwrap_or_default())
    }

    /// `GET {channel_id}`: one channel's call.
    pub async fn calls_channel(&self, channel_id: &str) -> Result<CallsChannel> {
        self.calls_get(channel_id, &[("mobilev2", "true".to_owned())])
            .await
    }

    /// `GET turn-credentials`: short-lived TURN servers, where
    /// [`CallsConfig::needs_turn_credentials`] says so.
    pub async fn calls_turn_credentials(&self) -> Result<Vec<CallsIceServer>> {
        let list: Option<Vec<CallsIceServer>> = self.calls_get("turn-credentials", &[]).await?;
        Ok(list.unwrap_or_default())
    }

    /// `POST calls/{channel_id}/dismiss-notification`: Ignore an incoming
    /// call, on all the user's devices.
    pub async fn calls_dismiss(&self, channel_id: &str) -> Result<()> {
        let url = self.plugin_url(&format!("{CALLS}/calls/{channel_id}/dismiss-notification"))?;
        self.send_to(Method::POST, url, &[], None, &[]).await?;
        Ok(())
    }

    async fn calls_get<T: serde::de::DeserializeOwned>(
        &self,
        path: &str,
        query: &[(&str, String)],
    ) -> Result<T> {
        let url = self.plugin_url(&format!("{CALLS}/{path}"))?;
        self.json_at(Method::GET, url, query, None::<&()>, &[])
            .await
    }
}
