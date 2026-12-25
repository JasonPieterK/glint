use crate::types::ProviderId;

/// Errors from every provider. Messages never contain keys or request URLs.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("No API key for {0:?}. Save one in Settings or set its environment variable.")]
    MissingKey(ProviderId),
    #[error("Invalid configuration: {0}")]
    Config(String),
    #[error("{0}")]
    Http(String),
    /// The server refused the request: the HTTP status and the text.
    #[error("{1}")]
    Status(u16, String),
    #[error("{0}")]
    Stream(String),
    #[error("{0}")]
    Process(String),
    #[error("Key store error: {0}")]
    Keyring(String),
    #[error("{0}")]
    Auth(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl From<reqwest::Error> for Error {
    fn from(e: reqwest::Error) -> Self {
        if e.is_timeout() {
            return Error::Http("The request took too long.".into());
        }
        // The URL can hold a key, so drop it before printing.
        Error::Http(format!("Request failed: {}", e.without_url()))
    }
}

/// Map an HTTP status to a short message. The response body is never shown.
pub(crate) fn status_error(label: &str, status: u16) -> Error {
    let text = match status {
        401 | 403 => format!("Check your {label} API key."),
        402 => format!("{label} has no credit left. Add credit to the account."),
        429 => format!("{label} is limiting requests. Wait a little, then retry."),
        s => format!("{label} returned {s}. The model may be unavailable."),
    };
    Error::Status(status, text)
}
