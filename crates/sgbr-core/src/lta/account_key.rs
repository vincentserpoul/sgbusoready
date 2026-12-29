//! The user's own LTA `DataMall` `AccountKey`: validation and on-disk storage.

use std::fmt;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::CoreError;
use crate::json_file;

/// Where a user requests a free `AccountKey`.
pub const REQUEST_KEY_URL: &str =
    "https://datamall.lta.gov.sg/content/datamall/en/request-for-api.html";

/// A `DataMall` `AccountKey`. `Debug` is redacted so it can't end up in a log.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AccountKey(String);

impl AccountKey {
    /// Accept a pasted key: whitespace is dropped (including any line break
    /// picked up while copying it out of an email). `None` when nothing is left
    /// or it holds characters that can't go in an HTTP header.
    #[must_use]
    pub fn parse(input: &str) -> Option<Self> {
        let key: String = input.split_whitespace().collect();
        (!key.is_empty() && key.bytes().all(|b| b.is_ascii_graphic())).then_some(Self(key))
    }

    /// The raw key, for the request header.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// Load the key saved at `path`.
    ///
    /// # Errors
    /// [`CoreError::Io`] if the file can't be read (including when it is
    /// missing), [`CoreError::Parse`] if it doesn't hold a usable key.
    pub fn load(path: &Path) -> Result<Self, CoreError> {
        json_file::load(path)
    }

    /// Save the key to `path` atomically, readable by the current user only.
    ///
    /// # Errors
    /// [`CoreError::Io`] on any filesystem failure.
    pub fn save(&self, path: &Path) -> Result<(), CoreError> {
        json_file::save(self, path)
    }
}

impl TryFrom<String> for AccountKey {
    type Error = &'static str;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        Self::parse(&value).ok_or("not a valid AccountKey")
    }
}

impl From<AccountKey> for String {
    fn from(key: AccountKey) -> Self {
        key.0
    }
}

impl fmt::Debug for AccountKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("AccountKey(<redacted>)")
    }
}

#[cfg(test)]
mod tests {
    use super::AccountKey;

    #[test]
    fn parse_drops_whitespace_from_a_pasted_key() {
        let key = AccountKey::parse("  abc+/\n12== ").expect("usable key");
        assert_eq!(key.expose(), "abc+/12==");
    }

    #[test]
    fn parse_rejects_blank_and_non_header_input() {
        assert!(AccountKey::parse(" \n ").is_none());
        assert!(AccountKey::parse("clé").is_none());
    }

    #[test]
    fn debug_never_prints_the_key() {
        let key = AccountKey::parse("s3cret").expect("usable key");
        assert!(!format!("{key:?}").contains("s3cret"));
    }

    #[test]
    fn save_then_load_round_trips() {
        let path = std::env::temp_dir().join(format!("sgbr_key_{}.json", std::process::id()));
        let key = AccountKey::parse("abc==").expect("usable key");
        key.save(&path).expect("save");
        assert_eq!(AccountKey::load(&path).expect("load"), key);
        let _ = std::fs::remove_file(&path);
    }
}
