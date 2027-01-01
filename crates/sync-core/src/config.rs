use crate::error::SyncError;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};

const BASE_IGNORES: &[&str] = &[
    ".DS_Store",
    "Thumbs.db",
    "desktop.ini",
    "*.tmp",
    "*.temp",
    "*.swp",
    "*.swo",
    "*~",
    "~$*",
    ".~lock.*",
];

const NOTES_IGNORES: &[&str] = &[
    ".obsidian/workspace.json",
    ".obsidian/workspace-mobile.json",
    ".obsidian/cache/",
    ".logseq/bak/",
];

const FINANCE_IGNORES: &[&str] = &["*.bak", "*.journal.lock"];

const BOOKS_LFS_PATTERNS: &[&str] = &[
    "*.pdf", "*.epub", "*.mobi", "*.azw3", "*.cbz", "*.cbr", "*.djvu",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FolderRecipe {
    Notes,
    FinanceLedgers,
    BooksEbooks,
    General,
}

impl FolderRecipe {
    pub fn display_name(self) -> &'static str {
        match self {
            Self::Notes => "Notes & Knowledge",
            Self::FinanceLedgers => "Finance & Ledgers",
            Self::BooksEbooks => "Books & eBooks",
            Self::General => "General Folder",
        }
    }

    pub fn auto_lfs_threshold_bytes(self) -> u64 {
        match self {
            Self::BooksEbooks => 5 * 1024 * 1024,
            Self::Notes | Self::FinanceLedgers | Self::General => 10 * 1024 * 1024,
        }
    }

    pub fn hard_raw_git_limit_bytes(self) -> u64 {
        95 * 1024 * 1024
    }

    /// Returns `(min_deleted_files, min_deleted_percent)` before mass-deletion circuit breaker trips.
    pub fn mass_deletion_thresholds(self) -> (usize, usize) {
        match self {
            Self::FinanceLedgers => (5, 20),
            Self::Notes | Self::BooksEbooks | Self::General => (20, 30),
        }
    }

    pub fn gitignore_contents(self) -> String {
        let mut lines: Vec<&str> = Vec::new();
        lines.push("# Managed by SafeFold");
        lines.extend_from_slice(BASE_IGNORES);
        match self {
            Self::Notes => lines.extend_from_slice(NOTES_IGNORES),
            Self::FinanceLedgers => lines.extend_from_slice(FINANCE_IGNORES),
            Self::BooksEbooks | Self::General => {}
        }
        let mut out = lines.join("\n");
        out.push('\n');
        out
    }

    pub fn gitattributes_contents(self) -> String {
        let mut lines = vec![
            "# Managed by SafeFold".to_string(),
            "* text=auto eol=lf".to_string(),
        ];
        if self == Self::BooksEbooks {
            for ext in BOOKS_LFS_PATTERNS {
                lines.push(format!("{ext} filter=lfs diff=lfs merge=lfs -text"));
            }
        }
        lines.join("\n") + "\n"
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct DeviceIdentity {
    pub device_id: String,
    pub device_name: String,
    pub author_name: String,
    pub author_email: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictMode {
    KeepBothCopies,
    DeveloperMarkers,
}

impl Default for ConflictMode {
    fn default() -> Self {
        Self::KeepBothCopies
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SyncedFolderConfig {
    pub id: String,
    pub name: String,
    pub local_path: PathBuf,
    pub remote_url: Option<String>,
    pub branch: String,
    pub recipe: FolderRecipe,
    pub paused: bool,
    pub auto_lfs: bool,
    pub space_saver_depth: Option<u32>,
    pub conflict_mode: ConflictMode,
    pub debounce_secs: u64,
    pub poll_interval_secs: u64,
    pub backup_retention_count: usize,
    pub backup_retention_days: u64,
}

impl SyncedFolderConfig {
    pub fn new(
        name: impl Into<String>,
        local_path: PathBuf,
        remote_url: Option<String>,
        recipe: FolderRecipe,
    ) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            name: name.into(),
            local_path,
            remote_url,
            branch: "main".to_string(),
            recipe,
            paused: false,
            auto_lfs: true,
            space_saver_depth: None,
            conflict_mode: ConflictMode::KeepBothCopies,
            debounce_secs: 5,
            poll_interval_secs: 300,
            backup_retention_count: 20,
            backup_retention_days: 14,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AppConfig {
    pub device: DeviceIdentity,
    pub folders: Vec<SyncedFolderConfig>,
}

impl AppConfig {
    pub fn load_from_path(path: &Path) -> Result<Self, SyncError> {
        let raw = fs::read_to_string(path)?;
        toml::from_str(&raw).map_err(|e| SyncError::Config(e.to_string()))
    }

    pub fn save_to_path(&self, path: &Path) -> Result<(), SyncError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let body = toml::to_string_pretty(self).map_err(|e| SyncError::Config(e.to_string()))?;
        fs::write(path, body)?;
        Ok(())
    }
}
