use thiserror::Error;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug, Error)]
pub enum Error {
    #[error("HTTP error: {0}")]
    Http(#[from] reqwest::Error),
    #[error("URL error: {0}")]
    Url(#[from] url::ParseError),
    #[error("decode error: {0}")]
    Decode(#[from] serde_json::Error),
    #[error("API error: {0:?}")]
    Api(ApiError),
    #[error("missing JWT — call auth::login first")]
    MissingJwt,
}

#[derive(Debug, Clone)]
pub struct ApiError {
    pub status: u16,
    pub body: String,
}
