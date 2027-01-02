//! The HTTP client, the registry token and one request with redirects.

use reqwest::header::{ACCEPT, AUTHORIZATION, LOCATION, RANGE};
use reqwest::{Client, Response, Url};
use tokio::sync::Mutex;
use tokio_util::sync::CancellationToken;

use super::error::{AttemptError, FetchError};
use super::pins::{self, Source};
use super::token::CachedToken;

pub(crate) struct Registry {
    pub(crate) client: Client,
    pub(crate) source: Source,
    pub(crate) registry_url: Url,
    pub(crate) token: Mutex<Option<CachedToken>>,
}

impl Registry {
    pub(crate) fn new(source: &Source) -> Result<Self, FetchError> {
        let registry_url = Url::parse(&source.registry).map_err(|_| FetchError::Unreachable)?;
        let client = Client::builder()
            .user_agent("pasokon")
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(source.limits.connect)
            .read_timeout(source.limits.idle)
            .https_only(!source.allow_plain_http)
            .build()
            .map_err(|_| FetchError::Unreachable)?;
        Ok(Self {
            client,
            source: source.clone(),
            registry_url,
            token: Mutex::new(None),
        })
    }

    pub(crate) async fn get(
        &self,
        url: &str,
        accept: Option<&str>,
        range: Option<u64>,
        auth: bool,
        cancel: &CancellationToken,
    ) -> Result<Response, AttemptError> {
        let mut current =
            Url::parse(url).map_err(|_| AttemptError::Fatal(FetchError::Unreachable))?;
        let range_header = range.map(|start| format!("bytes={start}-"));
        let mut redirects = 0usize;
        let mut redirected = false;
        loop {
            if cancel.is_cancelled() {
                return Err(AttemptError::Fatal(FetchError::Cancelled));
            }
            self.allowed(&current)?;
            let attach = auth && !redirected && same_origin(&current, &self.registry_url);
            let response = if attach {
                let token = self.token(cancel).await?;
                let first = self
                    .send_once(
                        &current,
                        accept,
                        range_header.as_deref(),
                        Some(&token),
                        cancel,
                    )
                    .await?;
                if matches!(first.status().as_u16(), 401 | 403) {
                    drop(first);
                    let fresh = self.refresh_token(&token, cancel).await?;
                    let retried = self
                        .send_once(
                            &current,
                            accept,
                            range_header.as_deref(),
                            Some(&fresh),
                            cancel,
                        )
                        .await?;
                    if matches!(retried.status().as_u16(), 401 | 403) {
                        return Err(AttemptError::Retry);
                    }
                    retried
                } else {
                    first
                }
            } else {
                self.send_once(&current, accept, range_header.as_deref(), None, cancel)
                    .await?
            };
            let status = response.status().as_u16();
            if matches!(status, 404 | 410) {
                return Err(AttemptError::Fatal(FetchError::Gone));
            }
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                if redirects >= pins::MAX_REDIRECTS {
                    return Err(AttemptError::Retry);
                }
                let location = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|value| value.to_str().ok())
                    .map(str::to_owned);
                drop(response);
                let Some(location) = location else {
                    return Err(AttemptError::Retry);
                };
                let next = current.join(&location).map_err(|_| AttemptError::Retry)?;
                current = next;
                redirects = redirects.saturating_add(1);
                redirected = true;
                continue;
            }
            return Ok(response);
        }
    }

    fn allowed(&self, url: &Url) -> Result<(), AttemptError> {
        match url.scheme() {
            "https" => Ok(()),
            "http" if self.source.allow_plain_http && url.host_str() == Some("127.0.0.1") => Ok(()),
            _ => Err(AttemptError::Retry),
        }
    }

    async fn send_once(
        &self,
        url: &Url,
        accept: Option<&str>,
        range: Option<&str>,
        token: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<Response, AttemptError> {
        let mut builder = self.client.get(url.clone());
        if let Some(value) = accept {
            builder = builder.header(ACCEPT, value);
        }
        if let Some(value) = range {
            builder = builder.header(RANGE, value);
        }
        if let Some(value) = token {
            builder = builder.header(AUTHORIZATION, format!("Bearer {value}"));
        }
        let request = builder.send();
        tokio::select! {
            _ = cancel.cancelled() => Err(AttemptError::Fatal(FetchError::Cancelled)),
            result = request => match result {
                Ok(response) => Ok(response),
                Err(_) => Err(AttemptError::Retry),
            },
        }
    }

    pub(crate) async fn send_plain(
        &self,
        mut url: Url,
        accept: Option<&str>,
        cancel: &CancellationToken,
    ) -> Result<Response, AttemptError> {
        let mut redirects = 0usize;
        loop {
            if cancel.is_cancelled() {
                return Err(AttemptError::Fatal(FetchError::Cancelled));
            }
            self.allowed(&url)?;
            let response = self.send_once(&url, accept, None, None, cancel).await?;
            let status = response.status().as_u16();
            if !matches!(status, 301 | 302 | 303 | 307 | 308) {
                return Ok(response);
            }
            if redirects >= pins::MAX_REDIRECTS {
                return Err(AttemptError::Retry);
            }
            let location = response
                .headers()
                .get(LOCATION)
                .and_then(|value| value.to_str().ok())
                .map(str::to_owned);
            drop(response);
            let Some(location) = location else {
                return Err(AttemptError::Retry);
            };
            let next = url.join(&location).map_err(|_| AttemptError::Retry)?;
            url = next;
            redirects = redirects.saturating_add(1);
        }
    }
}

fn same_origin(a: &Url, b: &Url) -> bool {
    a.scheme() == b.scheme()
        && a.host_str() == b.host_str()
        && a.port_or_known_default() == b.port_or_known_default()
}
