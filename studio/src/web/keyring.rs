//! The browser build's stand-in for the OS keychain. Secrets (the model API key,
//! the Enedi session) live only in the desktop app's keychain, so in the browser
//! nothing is ever stored: reads find no entry and writes are refused.

use std::fmt;

pub struct Entry;

#[derive(Debug)]
pub enum Error {
    NoEntry,
    NoStorageAccess,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoEntry => f.write_str("no entry"),
            Error::NoStorageAccess => f.write_str("the browser has no keychain"),
        }
    }
}

impl Entry {
    pub fn new(_service: &str, _account: &str) -> Result<Self, Error> {
        Ok(Self)
    }

    pub fn get_password(&self) -> Result<String, Error> {
        Err(Error::NoEntry)
    }

    pub fn set_password(&self, _: &str) -> Result<(), Error> {
        Err(Error::NoStorageAccess)
    }

    pub fn delete_credential(&self) -> Result<(), Error> {
        Err(Error::NoEntry)
    }
}
