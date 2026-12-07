//! OS Credential Vault abstraction.
//! Stores OAuth access tokens, refresh tokens, and client secrets outside SQLite and logs.

use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use crate::publisher::{PublisherError, PublisherResult};

pub const VAULT_SERVICE_NAME: &str = "AryoClipPublisher";

pub trait CredentialVault: Send + Sync {
    fn get_secret(&self, key_ref: &str) -> PublisherResult<Option<String>>;
    fn set_secret(&self, key_ref: &str, secret: &str) -> PublisherResult<()>;
    fn delete_secret(&self, key_ref: &str) -> PublisherResult<()>;
}

/// Production vault backed by Windows Credential Manager / macOS Keychain / Linux Secret Service.
pub struct OsKeyringVault {
    service: String,
}

impl OsKeyringVault {
    pub fn new() -> Self {
        Self {
            service: VAULT_SERVICE_NAME.to_string(),
        }
    }

    pub fn with_service(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }
}

impl Default for OsKeyringVault {
    fn default() -> Self {
        Self::new()
    }
}

impl CredentialVault for OsKeyringVault {
    fn get_secret(&self, key_ref: &str) -> PublisherResult<Option<String>> {
        let entry = keyring::Entry::new(&self.service, key_ref)
            .map_err(|e| PublisherError::Vault(format!("keyring init failed: {e}")))?;
        match entry.get_password() {
            Ok(val) => Ok(Some(val)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(PublisherError::Vault(format!("keyring read failed: {e}"))),
        }
    }

    fn set_secret(&self, key_ref: &str, secret: &str) -> PublisherResult<()> {
        if secret.trim().is_empty() {
            return self.delete_secret(key_ref);
        }
        let entry = keyring::Entry::new(&self.service, key_ref)
            .map_err(|e| PublisherError::Vault(format!("keyring init failed: {e}")))?;
        entry
            .set_password(secret)
            .map_err(|e| PublisherError::Vault(format!("keyring write failed: {e}")))
    }

    fn delete_secret(&self, key_ref: &str) -> PublisherResult<()> {
        let entry = keyring::Entry::new(&self.service, key_ref)
            .map_err(|e| PublisherError::Vault(format!("keyring init failed: {e}")))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(PublisherError::Vault(format!("keyring delete failed: {e}"))),
        }
    }
}

/// Thread-safe in-memory vault for isolated unit & integration tests.
#[derive(Debug, Default, Clone)]
pub struct InMemoryVault {
    store: Arc<RwLock<HashMap<String, String>>>,
}

impl InMemoryVault {
    pub fn new() -> Self {
        Self::default()
    }
}

impl CredentialVault for InMemoryVault {
    fn get_secret(&self, key_ref: &str) -> PublisherResult<Option<String>> {
        let guard = self
            .store
            .read()
            .map_err(|_| PublisherError::Vault("in-memory vault poisoned".into()))?;
        Ok(guard.get(key_ref).cloned())
    }

    fn set_secret(&self, key_ref: &str, secret: &str) -> PublisherResult<()> {
        if secret.trim().is_empty() {
            return self.delete_secret(key_ref);
        }
        let mut guard = self
            .store
            .write()
            .map_err(|_| PublisherError::Vault("in-memory vault poisoned".into()))?;
        guard.insert(key_ref.to_string(), secret.to_string());
        Ok(())
    }

    fn delete_secret(&self, key_ref: &str) -> PublisherResult<()> {
        let mut guard = self
            .store
            .write()
            .map_err(|_| PublisherError::Vault("in-memory vault poisoned".into()))?;
        guard.remove(key_ref);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn os_keyring_vault_roundtrip() {
        let vault = OsKeyringVault::with_service("AryoClipPublisherTest");
        let key = "aryoclip:test:roundtrip";
        vault.set_secret(key, "test_secret_val_123").expect("set_secret");
        let got = vault.get_secret(key).expect("get_secret");
        assert_eq!(got.as_deref(), Some("test_secret_val_123"));
        vault.delete_secret(key).expect("delete_secret");
        let after = vault.get_secret(key).expect("get_secret after delete");
        assert!(after.is_none());
    }
}
