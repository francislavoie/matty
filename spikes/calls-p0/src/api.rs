//! The few REST calls the spike needs: sign in, find the peer, open the DM,
//! and read the Calls plugin's version, config and call state.

use serde_json::{Value, json};

use crate::Res;

pub struct Api {
    http: reqwest::Client,
    pub base: String,
    pub token: String,
}

impl Api {
    /// Signs in with a password; the session token comes back in the `Token`
    /// header.
    pub async fn login(base: &str, login: &str, password: &str) -> Res<(Self, Value)> {
        let http = reqwest::Client::new();
        let response = http
            .post(format!("{base}/api/v4/users/login"))
            .json(&json!({ "login_id": login, "password": password }))
            .send()
            .await?;
        if !response.status().is_success() {
            return Err(format!("login failed: {}", response.status()).into());
        }
        let token = response
            .headers()
            .get("Token")
            .and_then(|v| v.to_str().ok())
            .ok_or("no Token header in the login response")?
            .to_owned();
        let me: Value = response.json().await?;
        let api = Self {
            http,
            base: base.to_owned(),
            token,
        };
        Ok((api, me))
    }

    pub async fn get(&self, path: &str) -> Res<Value> {
        let response = self
            .http
            .get(format!("{}{path}", self.base))
            .bearer_auth(&self.token)
            .send()
            .await?;
        let status = response.status();
        let body: Value = response.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            return Err(format!("GET {path}: {status} {body}").into());
        }
        Ok(body)
    }

    pub async fn post(&self, path: &str, body: Value) -> Res<Value> {
        let response = self
            .http
            .post(format!("{}{path}", self.base))
            .bearer_auth(&self.token)
            .json(&body)
            .send()
            .await?;
        let status = response.status();
        let body: Value = response.json().await.unwrap_or(Value::Null);
        if !status.is_success() {
            return Err(format!("POST {path}: {status} {body}").into());
        }
        Ok(body)
    }
}
