//! Authentication, credential storage abstractions, GitHub Device Flow,
//! conditional ETag checks, and multi-device cloud folder discovery.

pub mod github;
pub mod keyring_store;

pub use github::{parse_github_owner_repo, GitHubClient, RemoteTipCheck};
pub use keyring_store::OsKeyringStore;

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::{Arc, RwLock};
use thiserror::Error;

pub const SAFEFOLD_REPO_TOPIC: &str = "safefold-managed";

#[derive(Debug, Error)]
pub enum AuthError {
    #[error("credential store error: {0}")]
    Store(String),
    #[error("authentication expired or missing for account: {0}")]
    MissingCredentials(String),
    #[error("HTTP request failed: {0}")]
    Http(String),
    #[error("OAuth sign-in error: {0}")]
    OAuth(String),
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StoredCredential {
    pub account_id: String,
    pub username: String,
    pub email: String,
    pub access_token: String,
    pub refresh_token: Option<String>,
}

/// Abstract credential store backed by OS Keyring in production and memory in tests.
pub trait CredentialStore: Send + Sync {
    fn save(&self, cred: &StoredCredential) -> Result<(), AuthError>;
    fn load(&self, account_id: &str) -> Result<Option<StoredCredential>, AuthError>;
    fn delete(&self, account_id: &str) -> Result<(), AuthError>;
}

#[derive(Debug, Default, Clone)]
pub struct MemoryCredentialStore {
    inner: Arc<RwLock<HashMap<String, StoredCredential>>>,
}

impl CredentialStore for MemoryCredentialStore {
    fn save(&self, cred: &StoredCredential) -> Result<(), AuthError> {
        let mut guard = self
            .inner
            .write()
            .map_err(|e| AuthError::Store(e.to_string()))?;
        guard.insert(cred.account_id.clone(), cred.clone());
        Ok(())
    }

    fn load(&self, account_id: &str) -> Result<Option<StoredCredential>, AuthError> {
        let guard = self
            .inner
            .read()
            .map_err(|e| AuthError::Store(e.to_string()))?;
        Ok(guard.get(account_id).cloned())
    }

    fn delete(&self, account_id: &str) -> Result<(), AuthError> {
        let mut guard = self
            .inner
            .write()
            .map_err(|e| AuthError::Store(e.to_string()))?;
        guard.remove(account_id);
        Ok(())
    }
}

/// GitHub Device Flow step-1 response (RFC 8628).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeviceCodePrompt {
    pub device_code: String,
    pub user_code: String,
    pub verification_uri: String,
    pub expires_in: u64,
    pub interval: u64,
}

/// Remote synced folder discovered during 2nd-device onboarding.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct RemoteSyncedFolder {
    pub repo_name: String,
    pub display_name: String,
    pub clone_url: String,
    pub private: bool,
    pub size_kb: u64,
    pub topics: Vec<String>,
    pub updated_at: String,
}

/// Filters remote repositories to those managed by SafeFold so 2nd-device onboarding
/// shows a clean checklist instead of unrelated developer repos.
pub fn filter_safefold_repos(repos: Vec<RemoteSyncedFolder>) -> Vec<RemoteSyncedFolder> {
    repos
        .into_iter()
        .filter(|r| {
            r.topics
                .iter()
                .any(|t| t.eq_ignore_ascii_case(SAFEFOLD_REPO_TOPIC))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_only_safefold_managed_repos() {
        let repos = vec![
            RemoteSyncedFolder {
                repo_name: "notes-sync".into(),
                display_name: "Notes".into(),
                clone_url: "https://github.com/user/notes-sync.git".into(),
                private: true,
                size_kb: 120,
                topics: vec![SAFEFOLD_REPO_TOPIC.into()],
                updated_at: "2027-01-01T10:00:00Z".into(),
            },
            RemoteSyncedFolder {
                repo_name: "work-backend".into(),
                display_name: "work-backend".into(),
                clone_url: "https://github.com/user/work-backend.git".into(),
                private: true,
                size_kb: 45000,
                topics: vec!["rust".into()],
                updated_at: "2027-01-01T09:00:00Z".into(),
            },
        ];

        let filtered = filter_safefold_repos(repos);
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].display_name, "Notes");
    }
}
