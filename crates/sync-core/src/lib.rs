//! Core local-first Git sync engine, safety guardrails, conflict copy resolver,
//! and preflight environment inspector.

pub mod config;
pub mod conflict;
pub mod debounce;
pub mod engine;
pub mod error;
pub mod guardrails;
pub mod preflight;

pub use config::{AppConfig, ConflictMode, DeviceIdentity, FolderRecipe, SyncedFolderConfig};
pub use conflict::{
    format_conflict_filename, is_conflict_copy_name, ConflictCopyInfo, ConflictResolutionChoice,
};
pub use debounce::{should_ignore_event_path, DebounceTracker};
pub use engine::{
    clone_from_remote, collect_lfs_pointers_in_dir, init_folder, list_deleted_files, list_history,
    resolve_conflict, restore_file_version, sync_once, DeletedFileEntry, HistoryEntry, SyncOptions,
    SyncOutcome,
};
pub use error::SyncError;
pub use preflight::{inspect_system_environment, validate_candidate_folder, FolderScanSummary, PreflightReport};
