use thiserror::Error;

/// Errors returned by the public API.
#[derive(Debug, Error)]
pub enum Error {
    #[error("license error: {0}")]
    License(#[from] LicenseError),

    #[error("protocol error: {0}")]
    Protocol(#[from] ProtocolError),

    #[error("configuration error: {0}")]
    Config(String),

    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
}

/// License parsing, verification, or limit violations.
#[derive(Debug, Error)]
pub enum LicenseError {
    #[error("invalid license format")]
    InvalidFormat,

    #[error("invalid base64 encoding")]
    InvalidEncoding(#[from] base64::DecodeError),

    #[error("invalid JSON payload: {0}")]
    InvalidPayload(#[from] serde_json::Error),

    #[error("invalid Ed25519 signature")]
    BadSignature,

    #[error("license has expired")]
    Expired,

    #[error("evaluation limit exceeded: {0}")]
    LimitExceeded(String),

    #[error("ASDU type {0} is not allowed by the current license")]
    AsduTypeNotAllowed(u8),

    #[error("no public key configured for license verification")]
    MissingPublicKey,
}

/// Protocol-level errors (placeholder for future stack).
#[derive(Debug, Error)]
pub enum ProtocolError {
    #[error("{0}")]
    Message(String),
}
