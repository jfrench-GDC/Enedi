//! The browser build's stand-in for the OS keychain. Only the Enedi session is
//! kept, in the page's `localStorage`. The model API key belongs to the table's
//! host and is never stored in a browser: reads find no entry, writes are refused.

use std::fmt;

const SESSION: &str = "enedi-session";

pub struct Entry {
    key: Option<String>,
}

#[derive(Debug)]
pub enum Error {
    NoEntry,
    NoStorageAccess,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoEntry => f.write_str("no entry"),
            Error::NoStorageAccess => f.write_str("the browser keeps only your Enedi session"),
        }
    }
}

impl Entry {
    pub fn new(service: &str, account: &str) -> Result<Self, Error> {
        Ok(Self {
            key: (account == SESSION).then(|| format!("{service}.{account}")),
        })
    }

    pub fn get_password(&self) -> Result<String, Error> {
        let key = self.key.as_deref().ok_or(Error::NoEntry)?;
        crate::net::stored(key).ok_or(Error::NoEntry)
    }

    pub fn set_password(&self, value: &str) -> Result<(), Error> {
        let key = self.key.as_deref().ok_or(Error::NoStorageAccess)?;
        crate::net::store(key, Some(value)).map_err(|_| Error::NoStorageAccess)
    }

    pub fn delete_credential(&self) -> Result<(), Error> {
        let key = self.key.as_deref().ok_or(Error::NoEntry)?;
        crate::net::store(key, None).map_err(|_| Error::NoStorageAccess)
    }
}
