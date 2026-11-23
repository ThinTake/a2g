use thiserror::Error;

/// URI + envelope parse failures.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum UriParseError {
    #[error("bad scheme (expected a2g://): {0}")]
    BadScheme(String),
    #[error("bad namespace (expected tools|states|events|window): {0}")]
    BadNamespace(String),
    #[error("bad URI segment: {0}")]
    BadSegment(String),
    #[error("identifier must not be empty")]
    EmptyIdentifier,
}

/// Any protocol-level failure the broker can surface.
#[derive(Debug, Error)]
pub enum A2gError {
    #[error(transparent)]
    Uri(#[from] UriParseError),
    #[error("json error: {0}")]
    Json(String),
    #[error("rpc error {code}: {message}")]
    Rpc { code: i64, message: String },
}
