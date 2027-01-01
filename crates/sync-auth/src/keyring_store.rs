use crate::{AuthError, CredentialStore, StoredCredential};

const KEYRING_SERVICE: &str = "safefold";

/// OS-native keyring store (Secret Service on Linux, Credential Manager on Windows).
#[derive(Debug, Default, Clone)]
pub struct OsKeyringStore;

impl OsKeyringStore {
    fn entry(account_id: &str) -> Result<keyring::Entry, AuthError> {
        keyring::Entry::new(KEYRING_SERVICE, account_id)
            .map_err(|e| AuthError::Store(e.to_string()))
    }
}

impl CredentialStore for OsKeyringStore {
    fn save(&self, cred: &StoredCredential) -> Result<(), AuthError> {
        let json = serde_json::to_string(cred).map_err(|e| AuthError::Store(e.to_string()))?;
        Self::entry(&cred.account_id)?
            .set_password(&json)
            .map_err(|e| AuthError::Store(e.to_string()))
    }

    fn load(&self, account_id: &str) -> Result<Option<StoredCredential>, AuthError> {
        let entry = Self::entry(account_id)?;
        match entry.get_password() {
            Ok(raw) => {
                let cred =
                    serde_json::from_str(&raw).map_err(|e| AuthError::Store(e.to_string()))?;
                Ok(Some(cred))
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(AuthError::Store(e.to_string())),
        }
    }

    fn delete(&self, account_id: &str) -> Result<(), AuthError> {
        let entry = Self::entry(account_id)?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(AuthError::Store(e.to_string())),
        }
    }
}
