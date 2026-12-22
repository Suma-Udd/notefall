//! One error type. The message is written for the person using the app.

use std::fmt;

#[derive(Debug, Clone, PartialEq)]
pub enum Error {
    /// Something went wrong that the user can fix. The message says how.
    User(String),
    /// The user pressed stop.
    Cancelled,
}

pub type Result<T> = std::result::Result<T, Error>;

impl Error {
    pub fn user(msg: impl Into<String>) -> Self {
        Error::User(msg.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::User(m) => f.write_str(m),
            Error::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::User(e.to_string())
    }
}
