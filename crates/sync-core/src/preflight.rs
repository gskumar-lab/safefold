use crate::config::SyncedFolderConfig;
use crate::error::SyncError;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreflightReport {
    pub git_cli_available: bool,
    pub git_cli_version: Option<String>,
    pub detected_user_name: Option<String>,
    pub detected_user_email: Option<String>,
    pub detected_gpg_sign: bool,
    pub detected_ssh_keys: Vec<PathBuf>,
    pub ready_without_git_cli: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderScanSummary {
    pub path: PathBuf,
    pub file_count: usize,
    pub total_bytes: u64,
    pub large_files_over_10mb: usize,
    pub existing_git_repo: bool,
    pub is_safefold_managed: bool,
}

/// Inspects the system Git configuration and SSH keys gently without mutating anything.
pub fn inspect_system_environment() -> PreflightReport {
    let git_cli_version = Command::new("git")
        .arg("--version")
        .output()
        .ok()
        .filter(|out| out.status.success())
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string());

    let mut detected_user_name = None;
    let mut detected_user_email = None;
    let mut detected_gpg_sign = false;

    if let Ok(cfg) = git2::Config::open_default() {
        detected_user_name = cfg.get_string("user.name").ok();
        detected_user_email = cfg.get_string("user.email").ok();
        detected_gpg_sign = cfg.get_bool("commit.gpgsign").unwrap_or(false);
    }

    let mut detected_ssh_keys = Vec::new();
    if let Some(home) = home_dir_from_env() {
        let ssh_dir = home.join(".ssh");
        for name in ["id_ed25519", "id_rsa", "id_ecdsa"] {
            let candidate = ssh_dir.join(name);
            if candidate.exists() {
                detected_ssh_keys.push(candidate);
            }
        }
    }

    PreflightReport {
        git_cli_available: git_cli_version.is_some(),
        git_cli_version,
        detected_user_name,
        detected_user_email,
        detected_gpg_sign,
        detected_ssh_keys,
        ready_without_git_cli: true,
    }
}

pub fn home_dir_from_env() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
}

/// Validates a candidate directory before adding it to sync, blocking dangerous roots,
/// overlapping synced folders, and unconfirmed foreign developer `.git` repos.
pub fn validate_candidate_folder(
    candidate: &Path,
    existing_folders: &[SyncedFolderConfig],
    home_dir: Option<&Path>,
    allow_foreign_repo: bool,
) -> Result<FolderScanSummary, SyncError> {
    let canonical = fs::canonicalize(candidate).unwrap_or_else(|_| candidate.to_path_buf());

    if canonical.parent().is_none() {
        return Err(SyncError::DangerousFolder(
            "root directory cannot be synced".to_string(),
        ));
    }

    if let Some(home) = home_dir {
        let canonical_home = fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
        if canonical == canonical_home {
            return Err(SyncError::DangerousFolder(
                "your entire Home folder cannot be synced".to_string(),
            ));
        }
    }

    for sys in ["/etc", "/usr", "/var", "/bin", "/sbin", "/proc", "/sys", "/dev"] {
        if canonical == Path::new(sys) || canonical.starts_with(Path::new(sys)) {
            return Err(SyncError::DangerousFolder(
                "system directories cannot be synced".to_string(),
            ));
        }
    }

    for existing in existing_folders {
        let existing_canon = fs::canonicalize(&existing.local_path)
            .unwrap_or_else(|_| existing.local_path.clone());
        if canonical == existing_canon
            || canonical.starts_with(&existing_canon)
            || existing_canon.starts_with(&canonical)
        {
            return Err(SyncError::OverlappingFolder(existing.name.clone()));
        }
    }

    let git_dir = canonical.join(".git");
    let existing_git_repo = git_dir.exists();
    let mut is_safefold_managed = false;

    if existing_git_repo {
        if let Ok(repo) = git2::Repository::open(&canonical) {
            if let Ok(cfg) = repo.config() {
                is_safefold_managed = cfg.get_bool("safefold.managed").unwrap_or(false);
            }
            if !is_safefold_managed && !allow_foreign_repo {
                let remote = repo
                    .find_remote("origin")
                    .ok()
                    .and_then(|r| r.url().map(str::to_string));
                return Err(SyncError::ExistingForeignRepo {
                    path: canonical,
                    remote,
                });
            }
        }
    }

    let mut file_count = 0usize;
    let mut total_bytes = 0u64;
    let mut large_files_over_10mb = 0usize;

    if canonical.exists() {
        let mut stack = vec![canonical.clone()];
        while let Some(dir) = stack.pop() {
            let Ok(entries) = fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.file_name().and_then(|n| n.to_str()) == Some(".git") {
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    continue;
                };
                if meta.is_dir() {
                    stack.push(path);
                } else if meta.is_file() {
                    file_count += 1;
                    let len = meta.len();
                    total_bytes += len;
                    if len > 10 * 1024 * 1024 {
                        large_files_over_10mb += 1;
                    }
                }
            }
        }
    }

    Ok(FolderScanSummary {
        path: canonical,
        file_count,
        total_bytes,
        large_files_over_10mb,
        existing_git_repo,
        is_safefold_managed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::FolderRecipe;
    use tempfile::tempdir;

    #[test]
    fn blocks_home_root_and_overlapping_folders() {
        let tmp = tempdir().unwrap();
        let home = tmp.path();
        let notes = home.join("Notes");
        let sub = notes.join("Sub");
        fs::create_dir_all(&sub).unwrap();

        assert!(matches!(
            validate_candidate_folder(home, &[], Some(home), false),
            Err(SyncError::DangerousFolder(_))
        ));

        let existing = vec![SyncedFolderConfig::new(
            "Notes",
            notes.clone(),
            None,
            FolderRecipe::Notes,
        )];

        assert!(matches!(
            validate_candidate_folder(&sub, &existing, Some(home), false),
            Err(SyncError::OverlappingFolder(_))
        ));
    }

    #[test]
    fn detects_foreign_git_repo_unless_adopted() {
        let tmp = tempdir().unwrap();
        let dev_repo = tmp.path().join("my-code");
        fs::create_dir_all(&dev_repo).unwrap();
        git2::Repository::init(&dev_repo).unwrap();

        assert!(matches!(
            validate_candidate_folder(&dev_repo, &[], None, false),
            Err(SyncError::ExistingForeignRepo { .. })
        ));
        assert!(validate_candidate_folder(&dev_repo, &[], None, true).is_ok());
    }
}
