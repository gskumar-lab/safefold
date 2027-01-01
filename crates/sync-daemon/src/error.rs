use thiserror::Error;

#[derive(Debug, Error)]
pub enum DaemonError {
    #[error("state database error: {0}")]
    Db(#[from] rusqlite::Error),

    #[error("watcher error: {0}")]
    Watch(#[from] notify::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("sync core error: {0}")]
    Sync(#[from] sync_core::SyncError),

    #[error("IPC protocol error: {0}")]
    Ipc(String),
}
