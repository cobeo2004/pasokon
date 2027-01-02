//! The registry token and its renewal.

use std::time::{Duration, Instant};

use reqwest::Url;
use tokio_util::sync::CancellationToken;

use super::error::{AttemptError, FetchError};
use super::pins;
use super::registry::Registry;

const MAX_TOKEN_BYTES: usize = 64 * 1024;

pub(crate) struct CachedToken {
    pub(crate) value: String,
    pub(crate) expires: Instant,
}

impl Registry {
    pub(crate) async fn token(&self, cancel: &CancellationToken) -> Result<String, AttemptError> {
        let mut guard = self.token.lock().await;
        if let Some(cached) = guard.as_ref()
            && Instant::now() < cached.expires
        {
            return Ok(cached.value.clone());
        }
        let (value, expires) = self.request_token(cancel).await?;
        *guard = Some(CachedToken {
            value: value.clone(),
            expires,
        });
        Ok(value)
    }

    pub(crate) async fn refresh_token(
        &self,
        old: &str,
        cancel: &CancellationToken,
    ) -> Result<String, AttemptError> {
        let mut guard = self.token.lock().await;
        if let Some(cached) = guard.as_ref()
            && cached.value != old
            && Instant::now() < cached.expires
        {
            return Ok(cached.value.clone());
        }
        let (value, expires) = self.request_token(cancel).await?;
        *guard = Some(CachedToken {
            value: value.clone(),
            expires,
        });
        Ok(value)
    }

    async fn request_token(
        &self,
        cancel: &CancellationToken,
    ) -> Result<(String, Instant), AttemptError> {
        let token_url = format!(
            "{}/token?scope=repository:{}:pull&service=ghcr.io",
            self.source.registry.trim_end_matches('/'),
            self.source.repository
        );
        let url =
            Url::parse(&token_url).map_err(|_| AttemptError::Fatal(FetchError::Unreachable))?;
        let response = self
            .send_plain(url, Some("application/json"), cancel)
            .await?;
        let status = response.status().as_u16();
        match status {
            200 => {}
            404 | 410 => return Err(AttemptError::Fatal(FetchError::Gone)),
            401 | 403 => return Err(AttemptError::Fatal(FetchError::Unreachable)),
            _ => return Err(AttemptError::Retry),
        }
        let mut response = response;
        let mut body = Vec::new();
        loop {
            let chunk = tokio::select! {
                _ = cancel.cancelled() => return Err(AttemptError::Fatal(FetchError::Cancelled)),
                result = response.chunk() => match result {
                    Ok(Some(chunk)) => chunk,
                    Ok(None) => break,
                    Err(_) => return Err(AttemptError::Retry),
                },
            };
            if body.len().saturating_add(chunk.len()) > MAX_TOKEN_BYTES {
                return Err(AttemptError::Fatal(FetchError::Corrupt));
            }
            body.extend_from_slice(&chunk);
        }
        let value: serde_json::Value = serde_json::from_slice(&body)
            .map_err(|_| AttemptError::Fatal(FetchError::Unreachable))?;
        let token = match value.get("token").and_then(|item| item.as_str()) {
            Some(token) if !token.is_empty() => token.to_owned(),
            _ => return Err(AttemptError::Fatal(FetchError::Unreachable)),
        };
        let ttl = match value.get("expires_in").and_then(|item| item.as_u64()) {
            Some(seconds) => seconds,
            None => pins::TOKEN_DEFAULT_SECS,
        };
        let keep = ttl.saturating_sub(pins::TOKEN_EARLY_SECS);
        let now = Instant::now();
        let expires = match now.checked_add(Duration::from_secs(keep)) {
            Some(instant) => instant,
            None => now,
        };
        Ok((token, expires))
    }
}
