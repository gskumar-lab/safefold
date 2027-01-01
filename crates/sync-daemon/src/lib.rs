//! Background sync daemon: file watcher, adaptive debouncer, conditional remote
//! tip poller, SQLite state store, Unix socket IPC, and D-Bus notifications.

pub mod error;
pub mod ipc;
pub mod notify;
pub mod paths;
pub mod poller;
pub mod runner;
pub mod state;

pub use error::DaemonError;
pub use ipc::{
    send_ipc_request, AccountStatusDto, ConflictPreviewDto, FolderStatusDto, IpcRequest,
    IpcResponse,
};
pub use paths::{config_file_path, ipc_socket_path, state_db_path};
pub use runner::DaemonRunner;
pub use state::{FolderHealth, RepoRuntimeState, StateStore, StoredConflict};
