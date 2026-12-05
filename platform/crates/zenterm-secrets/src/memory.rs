//! In-process secret store (tests, ephemeral sessions).

use std::collections::HashMap;

use parking_lot::Mutex;
use secrecy::{ExposeSecret, SecretString};

use crate::{SecretError, SecretStore};

/// A [`SecretStore`] that keeps secrets in memory only (zeroized on drop).
#[derive(Default)]
pub struct MemoryStore {
    entries: Mutex<HashMap<(String, String), SecretString>>,
}

impl std::fmt::Debug for MemoryStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MemoryStore")
            .field("entries", &self.entries.lock().len())
            .finish()
    }
}

impl MemoryStore {
    /// Empty store.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of stored secrets.
    pub fn len(&self) -> usize {
        self.entries.lock().len()
    }

    /// `true` when nothing is stored.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl SecretStore for MemoryStore {
    fn get(&self, service: &str, account: &str) -> Result<Option<SecretString>, SecretError> {
        let entries = self.entries.lock();
        Ok(entries
            .get(&(service.to_owned(), account.to_owned()))
            .map(|s| SecretString::from(s.expose_secret().to_owned())))
    }

    fn set(&self, service: &str, account: &str, secret: &SecretString) -> Result<(), SecretError> {
        let copy = SecretString::from(secret.expose_secret().to_owned());
        self.entries
            .lock()
            .insert((service.to_owned(), account.to_owned()), copy);
        Ok(())
    }

    fn delete(&self, service: &str, account: &str) -> Result<(), SecretError> {
        self.entries
            .lock()
            .remove(&(service.to_owned(), account.to_owned()));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_get_replace_delete() {
        let s = MemoryStore::default();
        assert!(s.get("ssh", "a").unwrap().is_none());
        s.set("ssh", "a", &SecretString::from("one".to_string())).unwrap();
        s.set("ssh", "a", &SecretString::from("two".to_string())).unwrap();
        assert_eq!(s.get("ssh", "a").unwrap().unwrap().expose_secret(), "two");
        assert!(s.get("ssh", "b").unwrap().is_none());
        assert_eq!(s.len(), 1);
        s.delete("ssh", "a").unwrap();
        s.delete("ssh", "a").unwrap();
        assert!(s.is_empty());
    }

    #[test]
    fn debug_never_shows_secrets() {
        let s = MemoryStore::default();
        s.set("svc", "acct", &SecretString::from("needle-xyz".to_string()))
            .unwrap();
        let dbg = format!("{s:?} {:?}", s.get("svc", "acct").unwrap());
        assert!(!dbg.contains("needle"));
    }

    #[test]
    fn usable_as_trait_object() {
        let s: Box<dyn SecretStore> = Box::new(MemoryStore::new());
        s.set("x", "y", &SecretString::from("z".to_string())).unwrap();
        assert!(s.get("x", "y").unwrap().is_some());
    }
}
