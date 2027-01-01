use crate::config::FolderRecipe;
use crate::error::SyncError;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const WINDOWS_RESERVED_NAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

const WINDOWS_INVALID_CHARS: &[char] = &['<', '>', ':', '"', '|', '?', '*'];

/// Validates that a relative path is portable across Linux, Windows, and Android.
pub fn check_filename_portability(rel_path: &str) -> Option<String> {
    let normalized = rel_path.replace('\\', "/");
    for component in normalized.split('/') {
        if component.is_empty() || component == "." || component == ".." {
            continue;
        }
        if component.ends_with('.') || component.ends_with(' ') {
            return Some("cannot end with a dot or space on Windows".to_string());
        }
        for ch in component.chars() {
            if ch.is_control() || WINDOWS_INVALID_CHARS.contains(&ch) {
                return Some(format!("contains '{ch}', which is reserved on Windows"));
            }
        }
        let stem = component.split('.').next().unwrap_or(component);
        if WINDOWS_RESERVED_NAMES
            .iter()
            .any(|reserved| reserved.eq_ignore_ascii_case(stem))
        {
            return Some(format!("'{stem}' is a reserved system name on Windows"));
        }
    }
    None
}

/// Detects pairs of relative paths that collide on case-insensitive filesystems (Windows/Android).
pub fn find_case_collisions(paths: &[String]) -> Vec<(String, String)> {
    let mut seen: HashMap<String, String> = HashMap::with_capacity(paths.len());
    let mut collisions = Vec::new();

    for path in paths {
        let lower = path.to_ascii_lowercase();
        if let Some(existing) = seen.get(&lower) {
            if existing != path {
                collisions.push((existing.clone(), path.clone()));
            }
        } else {
            seen.insert(lower, path.clone());
        }
    }
    collisions
}

/// Trips the mass-deletion circuit breaker if an unusually large batch of files disappeared at once.
pub fn check_mass_deletion(
    tracked_count: usize,
    deleted_count: usize,
    recipe: FolderRecipe,
) -> Result<(), SyncError> {
    if tracked_count == 0 || deleted_count == 0 {
        return Ok(());
    }
    let (min_files, min_pct) = recipe.mass_deletion_thresholds();
    let pct = (deleted_count * 100) / tracked_count;
    if deleted_count >= min_files && pct >= min_pct {
        return Err(SyncError::MassDeletionBlocked {
            deleted_count,
            total_count: tracked_count,
        });
    }
    Ok(())
}

/// Returns `true` when an I/O error indicates a mandatory Windows file lock
/// (`ERROR_SHARING_VIOLATION` = 32, `ERROR_LOCK_VIOLATION` = 33).
pub fn is_windows_sharing_violation(err: &std::io::Error) -> bool {
    matches!(err.raw_os_error(), Some(32 | 33))
}

/// Converts an absolute Windows path to extended-length `\\?\` form when needed
/// to bypass legacy 260-character `MAX_PATH` limits.
pub fn to_extended_windows_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let s = path.to_string_lossy();
        if path.is_absolute() && !s.starts_with(r"\\?\") {
            return PathBuf::from(format!(r"\\?\{s}"));
        }
    }
    path.to_path_buf()
}

/// Removes stale `.git/index.lock` or `.git/HEAD.lock` files left behind by crashes/power cuts.
pub fn clean_stale_locks(git_dir: &Path, max_age: Duration, now: SystemTime) -> Result<Vec<PathBuf>, SyncError> {
    let mut cleaned = Vec::new();
    for lock_name in ["index.lock", "HEAD.lock"] {
        let lock_path = git_dir.join(lock_name);
        if !lock_path.exists() {
            continue;
        }
        let meta = fs::metadata(&lock_path)?;
        let modified = meta.modified().unwrap_or(now);
        let age = now.duration_since(modified).unwrap_or(Duration::ZERO);
        if age >= max_age {
            fs::remove_file(&lock_path)?;
            cleaned.push(lock_path);
        }
    }
    Ok(cleaned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[test]
    fn validates_cross_platform_filenames() {
        assert!(check_filename_portability("notes/hello.md").is_none());
        assert!(check_filename_portability("notes/meeting:10am.md").is_some());
        assert!(check_filename_portability("CON.txt").is_some());
        assert!(check_filename_portability("trailing.").is_some());
    }

    #[test]
    fn detects_case_collisions() {
        let paths = vec![
            "Notes/Todo.md".to_string(),
            "Notes/todo.md".to_string(),
            "Books/Rust.pdf".to_string(),
        ];
        let hits = find_case_collisions(&paths);
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0, "Notes/Todo.md");
        assert_eq!(hits[0].1, "Notes/todo.md");
    }

    #[test]
    fn mass_deletion_circuit_breaker_respects_recipe_sensitivity() {
        assert!(check_mass_deletion(100, 3, FolderRecipe::Notes).is_ok());
        assert!(matches!(
            check_mass_deletion(100, 35, FolderRecipe::Notes),
            Err(SyncError::MassDeletionBlocked { .. })
        ));
        assert!(matches!(
            check_mass_deletion(20, 6, FolderRecipe::FinanceLedgers),
            Err(SyncError::MassDeletionBlocked { .. })
        ));
    }

    #[test]
    fn cleans_stale_index_lock_only_when_expired() {
        let dir = tempdir().unwrap();
        let lock = dir.path().join("index.lock");
        fs::write(&lock, b"").unwrap();

        let now = SystemTime::now();
        let fresh = clean_stale_locks(dir.path(), Duration::from_secs(120), now).unwrap();
        assert!(fresh.is_empty());
        assert!(lock.exists());

        let later = now + Duration::from_secs(180);
        let stale = clean_stale_locks(dir.path(), Duration::from_secs(120), later).unwrap();
        assert_eq!(stale.len(), 1);
        assert!(!lock.exists());
    }
}
