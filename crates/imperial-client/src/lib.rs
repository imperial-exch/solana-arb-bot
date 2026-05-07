//! Async client for the Imperial Trading API (`https://api.imperial.space`).
//!
//! Phase-0 scope: read endpoints + JWT auth round-trip. Trading endpoints
//! are stubbed and filled in P3/P4.

pub mod auth;
pub mod error;
pub mod reads;
pub mod trading;
pub mod types;

pub use error::{ApiError, Error, Result};

use std::sync::Arc;
use std::time::Duration;
use tokio::sync::RwLock;
use url::Url;

#[derive(Clone)]
pub struct Client {
    inner: Arc<Inner>,
}

struct Inner {
    base: Url,
    http: reqwest::Client,
    jwt: RwLock<Option<Jwt>>,
}

#[derive(Clone, Debug)]
pub struct Jwt {
    pub token: String,
    pub expires_at_unix: i64,
}

impl Client {
    pub fn new(base_url: &str) -> Result<Self> {
        let base = Url::parse(base_url).map_err(Error::from)?;
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .user_agent(concat!("solana-arb-bot/", env!("CARGO_PKG_VERSION")))
            .build()?;
        Ok(Self {
            inner: Arc::new(Inner {
                base,
                http,
                jwt: RwLock::new(None),
            }),
        })
    }

    pub(crate) fn http(&self) -> &reqwest::Client {
        &self.inner.http
    }

    pub(crate) fn url(&self, path: &str) -> Result<Url> {
        self.inner.base.join(path).map_err(Error::from)
    }

    pub async fn set_jwt(&self, jwt: Jwt) {
        *self.inner.jwt.write().await = Some(jwt);
    }

    pub async fn jwt(&self) -> Option<Jwt> {
        self.inner.jwt.read().await.clone()
    }
}
