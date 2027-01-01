//! Pure-Rust Git LFS pointer handling, local object store, batch API types,
//! and cache pruning so large files (PDFs, EPUBs, media) work identically on
//! Linux, Windows, and Android without external `git-lfs` binaries.

pub mod client;

pub use client::{lfs_batch_endpoint, LfsHttpClient};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};
use thiserror::Error;

pub const LFS_POINTER_VERSION: &str = "https://git-lfs.github.com/spec/v1";
const MAX_POINTER_BYTES: usize = 1024;

#[derive(Debug, Error)]
pub enum LfsError {
    #[error("invalid LFS pointer: {0}")]
    InvalidPointer(String),
    #[error("LFS network error: {0}")]
    Network(String),
    #[error("I/O error in LFS store: {0}")]
    Io(#[from] std::io::Error),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LfsPointer {
    pub oid: String,
    pub size: u64,
}

impl LfsPointer {
    /// Formats a canonical Git LFS pointer file.
    pub fn to_pointer_bytes(&self) -> Vec<u8> {
        format!(
            "version {LFS_POINTER_VERSION}\noid sha256:{}\nsize {}\n",
            self.oid, self.size
        )
        .into_bytes()
    }
}

/// Returns true if `bytes` looks like a Git LFS pointer file.
pub fn is_lfs_pointer(bytes: &[u8]) -> bool {
    parse_pointer(bytes).is_some()
}

/// Parses a Git LFS pointer file; returns `None` if `bytes` is normal file content.
pub fn parse_pointer(bytes: &[u8]) -> Option<LfsPointer> {
    if bytes.len() > MAX_POINTER_BYTES {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let mut has_version = false;
    let mut oid: Option<String> = None;
    let mut size: Option<u64> = None;

    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("version ") {
            if rest.trim() == LFS_POINTER_VERSION {
                has_version = true;
            } else {
                return None;
            }
        } else if let Some(rest) = line.strip_prefix("oid sha256:") {
            let hex = rest.trim();
            if hex.len() == 64 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                oid = Some(hex.to_ascii_lowercase());
            } else {
                return None;
            }
        } else if let Some(rest) = line.strip_prefix("size ") {
            size = rest.trim().parse::<u64>().ok();
        }
    }

    if has_version {
        Some(LfsPointer {
            oid: oid?,
            size: size?,
        })
    } else {
        None
    }
}

/// Computes the canonical `.git/lfs/objects/<aa>/<bb>/<oid>` path for an OID.
pub fn object_path(git_dir: &Path, oid: &str) -> Result<PathBuf, LfsError> {
    if oid.len() < 4 || !oid.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(LfsError::InvalidPointer(format!("invalid sha256 oid: {oid}")));
    }
    Ok(git_dir
        .join("lfs")
        .join("objects")
        .join(&oid[0..2])
        .join(&oid[2..4])
        .join(oid))
}

/// Stores raw bytes into the local `.git/lfs/objects` cache atomically and returns its pointer.
pub fn store_local_object(git_dir: &Path, data: &[u8]) -> Result<LfsPointer, LfsError> {
    let mut hasher = Sha256::new();
    hasher.update(data);
    let digest = hasher.finalize();
    let oid = format!("{digest:x}");
    let size = data.len() as u64;

    let dest = object_path(git_dir, &oid)?;
    if !dest.exists() {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let tmp_path = dest.with_extension("tmp");
        {
            let mut f = fs::File::create(&tmp_path)?;
            f.write_all(data)?;
            f.sync_all()?;
        }
        fs::rename(tmp_path, &dest)?;
    }

    Ok(LfsPointer { oid, size })
}

/// Reads an object from the local `.git/lfs/objects` cache if present.
pub fn read_local_object(git_dir: &Path, oid: &str) -> Result<Option<Vec<u8>>, LfsError> {
    let path = object_path(git_dir, oid)?;
    if !path.exists() {
        return Ok(None);
    }
    Ok(Some(fs::read(path)?))
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct PruneStats {
    pub removed_objects: usize,
    pub reclaimed_bytes: u64,
}

/// Removes unreferenced local LFS objects older than `max_age` to prevent disk bloat.
pub fn prune_local_cache(
    git_dir: &Path,
    referenced_oids: &HashSet<String>,
    max_age: Duration,
    now: SystemTime,
) -> Result<PruneStats, LfsError> {
    let objects_root = git_dir.join("lfs").join("objects");
    if !objects_root.exists() {
        return Ok(PruneStats::default());
    }

    let mut stats = PruneStats::default();
    let mut stack = vec![objects_root];

    while let Some(dir) = stack.pop() {
        for entry in fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            let meta = entry.metadata()?;
            if meta.is_dir() {
                stack.push(path);
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if referenced_oids.contains(name) {
                continue;
            }
            let modified = meta.modified().unwrap_or(now);
            let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
            if age >= max_age {
                let len = meta.len();
                fs::remove_file(&path)?;
                stats.removed_objects += 1;
                stats.reclaimed_bytes += len;
            }
        }
    }

    Ok(stats)
}

/// Git LFS Batch API request payload (`POST <remote>.git/info/lfs/objects/batch`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchRequest {
    pub operation: String,
    pub transfers: Vec<String>,
    pub objects: Vec<BatchObjectSpec>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hash_algo: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchObjectSpec {
    pub oid: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchResponse {
    pub transfer: Option<String>,
    pub objects: Vec<BatchObjectResult>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchObjectResult {
    pub oid: String,
    pub size: u64,
    #[serde(default)]
    pub authenticated: Option<bool>,
    #[serde(default)]
    pub actions: Option<BatchActions>,
    #[serde(default)]
    pub error: Option<BatchObjectError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchActions {
    pub upload: Option<TransferAction>,
    pub download: Option<TransferAction>,
    pub verify: Option<TransferAction>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferAction {
    pub href: String,
    #[serde(default)]
    pub header: std::collections::HashMap<String, String>,
    #[serde(default)]
    pub expires_in: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchObjectError {
    pub code: u16,
    pub message: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn roundtrip_pointer_and_store() {
        let dir = tempdir().unwrap();
        let data = b"hello ebook binary bytes";
        let ptr = store_local_object(dir.path(), data).unwrap();
        let encoded = ptr.to_pointer_bytes();
        let parsed = parse_pointer(&encoded).expect("valid pointer");
        assert_eq!(parsed, ptr);
        assert!(is_lfs_pointer(&encoded));
        assert!(!is_lfs_pointer(data));

        let loaded = read_local_object(dir.path(), &ptr.oid).unwrap().unwrap();
        assert_eq!(loaded, data);
    }

    #[test]
    fn prune_removes_only_unreferenced_expired_blobs() {
        let dir = tempdir().unwrap();
        let keep_ptr = store_local_object(dir.path(), b"keep me").unwrap();
        let drop_ptr = store_local_object(dir.path(), b"drop me old").unwrap();

        let mut referenced = HashSet::new();
        referenced.insert(keep_ptr.oid.clone());

        let future = SystemTime::now() + Duration::from_secs(3600);
        let stats = prune_local_cache(
            dir.path(),
            &referenced,
            Duration::from_secs(60),
            future,
        )
        .unwrap();

        assert_eq!(stats.removed_objects, 1);
        assert!(read_local_object(dir.path(), &keep_ptr.oid).unwrap().is_some());
        assert!(read_local_object(dir.path(), &drop_ptr.oid).unwrap().is_none());
    }
}
