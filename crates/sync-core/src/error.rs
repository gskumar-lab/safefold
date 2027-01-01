use std::path::PathBuf;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum SyncError {
    #[error("unsafe folder selected: {0}")]
    DangerousFolder(String),

    #[error("folder is inside or overlaps an already-synced folder: {0}")]
    OverlappingFolder(String),

    #[error("folder already has a separate Git backup ({remote:?}) at {path}")]
    ExistingForeignRepo {
        path: PathBuf,
        remote: Option<String>,
    },

    #[error("synced folder is missing or moved: {0}")]
    FolderMissing(PathBuf),

    #[error("mass deletion paused ({deleted_count} of {total_count} files removed)")]
    MassDeletionBlocked {
        deleted_count: usize,
        total_count: usize,
    },

    #[error("case-only filename collision between '{existing}' and '{incoming}'")]
    CaseCollision { existing: String, incoming: String },

    #[error("filename '{path}' is not compatible across Windows/Android: {reason}")]
    InvalidPortableFilename { path: String, reason: String },

    #[error("file '{path}' ({size_bytes} bytes) exceeds size cap ({limit_bytes} bytes)")]
    OversizedFile {
        path: String,
        size_bytes: u64,
        limit_bytes: u64,
    },

    #[error("authentication required: {0}")]
    AuthRequired(String),

    #[error("missing author identity")]
    MissingIdentity,

    #[error("configuration error: {0}")]
    Config(String),

    #[error("git engine error: {0}")]
    Git(#[from] git2::Error),

    #[error("file '{0}' is currently open in another program")]
    FileInUse(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("large-file storage error: {0}")]
    Lfs(#[from] sync_lfs::LfsError),
}

impl SyncError {
    /// Returns a plain-English, zero-jargon message suitable for end-user UIs and notifications.
    pub fn user_message(&self) -> String {
        match self {
            Self::DangerousFolder(reason) => format!(
                "This folder cannot be synced safely ({reason}). Pick a personal folder like Documents/Notes."
            ),
            Self::OverlappingFolder(other) => format!(
                "This folder overlaps with '{other}', which is already syncing. Pick a separate folder."
            ),
            Self::ExistingForeignRepo { path, .. } => format!(
                "'{0}' already has its own separate version history. Confirm if you want SafeFold to manage it.",
                path.display()
            ),
            Self::FolderMissing(path) => format!(
                "'{0}' could not be found. Syncing is paused so your cloud files stay safe.",
                path.display()
            ),
            Self::MassDeletionBlocked {
                deleted_count,
                total_count,
            } => format!(
                "{deleted_count} of {total_count} files were deleted at once. Syncing paused to protect your backup—confirm to continue or restore them."
            ),
            Self::CaseCollision { existing, incoming } => format!(
                "'{incoming}' and '{existing}' differ only by capital letters. Rename one so syncing works on Windows and Android."
            ),
            Self::InvalidPortableFilename { path, reason } => format!(
                "'{path}' cannot be synced to Windows/Android ({reason}). Rename it to continue."
            ),
            Self::OversizedFile {
                path,
                size_bytes,
                limit_bytes,
            } => {
                let mb = *size_bytes as f64 / (1024.0 * 1024.0);
                let cap_mb = *limit_bytes as f64 / (1024.0 * 1024.0);
                format!(
                    "'{path}' ({mb:.1} MB) is larger than the {cap_mb:.0} MB limit. Keep it on this device only or use large-file cloud storage."
                )
            }
            Self::AuthRequired(_) => {
                "Your cloud account needs to sign in again. Local changes are still saved safely."
                    .to_string()
            }
            Self::MissingIdentity => {
                "Please sign in or enter your display name before syncing.".to_string()
            }
            Self::Config(msg) => format!("Settings issue: {msg}"),
            Self::Git(err) => {
                let msg = err.message().to_string();
                if msg.contains("authentication") || msg.contains("credentials") {
                    "Could not sign in to your cloud backup. Please reconnect your account."
                        .to_string()
                } else {
                    format!("Sync could not complete right now ({msg}). Will retry automatically.")
                }
            }
            Self::FileInUse(path) => format!(
                "Waiting for '{path}' to be closed in another app before syncing."
            ),
            Self::Io(err) => format!("Could not read or write a local file ({err})."),
            Self::Lfs(err) => format!("Large-file storage issue ({err})."),
        }
    }
}
