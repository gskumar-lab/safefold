//! UniFFI bindings exposing `sync-core` to Kotlin/Android.

use std::path::PathBuf;
use sync_auth::StoredCredential;
use sync_core::{
    clone_from_remote, init_folder, list_deleted_files, list_history, resolve_conflict,
    restore_file_version, sync_once, ConflictResolutionChoice, DeviceIdentity, FolderRecipe,
    SyncError, SyncOptions, SyncedFolderConfig,
};

uniffi::setup_scaffolding!();

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum FfiSyncError {
    #[error("{message}")]
    Message { message: String },
}

impl From<SyncError> for FfiSyncError {
    fn from(value: SyncError) -> Self {
        Self::Message {
            message: value.user_message(),
        }
    }
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum FfiFolderRecipe {
    Notes,
    FinanceLedgers,
    BooksEbooks,
    General,
}

impl From<FfiFolderRecipe> for FolderRecipe {
    fn from(value: FfiFolderRecipe) -> Self {
        match value {
            FfiFolderRecipe::Notes => FolderRecipe::Notes,
            FfiFolderRecipe::FinanceLedgers => FolderRecipe::FinanceLedgers,
            FfiFolderRecipe::BooksEbooks => FolderRecipe::BooksEbooks,
            FfiFolderRecipe::General => FolderRecipe::General,
        }
    }
}

#[derive(Debug, Clone, Copy, uniffi::Enum)]
pub enum FfiConflictChoice {
    KeepMine,
    KeepTheirs,
    KeepBoth,
}

impl From<FfiConflictChoice> for ConflictResolutionChoice {
    fn from(value: FfiConflictChoice) -> Self {
        match value {
            FfiConflictChoice::KeepMine => ConflictResolutionChoice::KeepMine,
            FfiConflictChoice::KeepTheirs => ConflictResolutionChoice::KeepTheirs,
            FfiConflictChoice::KeepBoth => ConflictResolutionChoice::KeepBoth,
        }
    }
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiConflictInfo {
    pub original_path: String,
    pub conflict_copy_path: String,
    pub source_device: String,
    pub is_binary: bool,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiSyncOutcome {
    pub local_committed: bool,
    pub pushed_remote: bool,
    pub fast_forwarded: bool,
    pub merged_cleanly: bool,
    pub conflicts: Vec<FfiConflictInfo>,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiHistoryItem {
    pub id: String,
    pub timestamp_iso: String,
    pub summary: String,
}

#[derive(Debug, Clone, uniffi::Record)]
pub struct FfiDeletedItem {
    pub path: String,
    pub commit_id: String,
    pub deleted_at_iso: String,
}

fn make_identity(device_name: String, author_name: String, author_email: String) -> DeviceIdentity {
    DeviceIdentity {
        device_id: format!("android-{device_name}"),
        device_name,
        author_name,
        author_email,
    }
}

#[uniffi::export]
pub fn ffi_init_folder(
    name: String,
    local_path: String,
    remote_url: Option<String>,
    recipe: FfiFolderRecipe,
    device_name: String,
    author_name: String,
    author_email: String,
) -> Result<(), FfiSyncError> {
    let cfg = SyncedFolderConfig::new(name, PathBuf::from(local_path), remote_url, recipe.into());
    let id = make_identity(device_name, author_name, author_email);
    init_folder(&cfg, &id)?;
    Ok(())
}

#[uniffi::export]
pub fn ffi_clone_space_saver(
    name: String,
    local_path: String,
    remote_url: String,
    recipe: FfiFolderRecipe,
    space_saver_depth: Option<u32>,
    device_name: String,
    author_name: String,
    author_email: String,
    username: Option<String>,
    access_token: Option<String>,
) -> Result<(), FfiSyncError> {
    let mut cfg = SyncedFolderConfig::new(
        name,
        PathBuf::from(local_path),
        Some(remote_url.clone()),
        recipe.into(),
    );
    cfg.space_saver_depth = space_saver_depth;
    let id = make_identity(device_name, author_name, author_email);
    let cred = match (username, access_token) {
        (Some(u), Some(t)) => Some(StoredCredential {
            account_id: "github:default".into(),
            username: u,
            email: id.author_email.clone(),
            access_token: t,
            refresh_token: None,
        }),
        _ => None,
    };
    clone_from_remote(&cfg, &id, &remote_url, cred.as_ref())?;
    Ok(())
}

#[uniffi::export]
pub fn ffi_sync_once(
    name: String,
    local_path: String,
    remote_url: Option<String>,
    recipe: FfiFolderRecipe,
    device_name: String,
    author_name: String,
    author_email: String,
    username: Option<String>,
    access_token: Option<String>,
) -> Result<FfiSyncOutcome, FfiSyncError> {
    let cfg = SyncedFolderConfig::new(name, PathBuf::from(local_path), remote_url, recipe.into());
    let id = make_identity(device_name, author_name, author_email);
    let cred = match (username, access_token) {
        (Some(u), Some(t)) => Some(StoredCredential {
            account_id: "github:default".into(),
            username: u,
            email: id.author_email.clone(),
            access_token: t,
            refresh_token: None,
        }),
        _ => None,
    };
    let out = sync_once(&cfg, &id, cred.as_ref(), &SyncOptions::default())?;
    Ok(FfiSyncOutcome {
        local_committed: out.local_committed,
        pushed_remote: out.pushed_remote,
        fast_forwarded: out.fast_forwarded,
        merged_cleanly: out.merged_cleanly,
        conflicts: out
            .conflicts_created
            .into_iter()
            .map(|c| FfiConflictInfo {
                original_path: c.original_path,
                conflict_copy_path: c.conflict_copy_path,
                source_device: c.source_device,
                is_binary: c.is_binary,
            })
            .collect(),
    })
}

#[uniffi::export]
pub fn ffi_resolve_conflict(
    local_path: String,
    original_rel_path: String,
    conflict_copy_rel_path: String,
    choice: FfiConflictChoice,
    device_name: String,
    author_name: String,
    author_email: String,
) -> Result<(), FfiSyncError> {
    let id = make_identity(device_name, author_name, author_email);
    resolve_conflict(
        &PathBuf::from(local_path),
        &id,
        &original_rel_path,
        &conflict_copy_rel_path,
        choice.into(),
    )?;
    Ok(())
}

#[uniffi::export]
pub fn ffi_list_history(local_path: String, limit: u32) -> Result<Vec<FfiHistoryItem>, FfiSyncError> {
    let items = list_history(&PathBuf::from(local_path), limit as usize)?;
    Ok(items
        .into_iter()
        .map(|h| FfiHistoryItem {
            id: h.id,
            timestamp_iso: h.timestamp_utc.to_rfc3339(),
            summary: h.summary,
        })
        .collect())
}

#[uniffi::export]
pub fn ffi_list_deleted(local_path: String, limit: u32) -> Result<Vec<FfiDeletedItem>, FfiSyncError> {
    let items = list_deleted_files(&PathBuf::from(local_path), limit as usize)?;
    Ok(items
        .into_iter()
        .map(|d| FfiDeletedItem {
            path: d.path,
            commit_id: d.commit_id,
            deleted_at_iso: d.deleted_at_utc.to_rfc3339(),
        })
        .collect())
}

#[uniffi::export]
pub fn ffi_restore_file(
    local_path: String,
    commit_id: String,
    rel_path: String,
    device_name: String,
    author_name: String,
    author_email: String,
) -> Result<(), FfiSyncError> {
    let id = make_identity(device_name, author_name, author_email);
    restore_file_version(&PathBuf::from(local_path), &commit_id, &rel_path, &id)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn ffi_init_and_sync_roundtrip() {
        let tmp = tempdir().unwrap();
        let dir = tmp.path().join("android-notes");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("hello.md"), "from android\n").unwrap();

        ffi_init_folder(
            "Notes".into(),
            dir.display().to_string(),
            None,
            FfiFolderRecipe::Notes,
            "Pixel-8".into(),
            "Alex".into(),
            "alex@example.com".into(),
        )
        .unwrap();

        let history = ffi_list_history(dir.display().to_string(), 10).unwrap();
        assert_eq!(history.len(), 1);
    }
}
