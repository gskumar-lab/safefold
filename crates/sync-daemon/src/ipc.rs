use crate::error::DaemonError;
use crate::state::{FolderHealth, StoredConflict};
use serde::{Deserialize, Serialize};
use std::path::Path;
use sync_auth::{DeviceCodePrompt, RemoteSyncedFolder};
use sync_core::{
    ConflictResolutionChoice, DeletedFileEntry, FolderRecipe, HistoryEntry, PreflightReport,
};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "method", content = "params", rename_all = "snake_case")]
pub enum IpcRequest {
    Ping,
    Doctor,
    ListStatus,
    SyncNow {
        folder_id: Option<String>,
    },
    PauseFolder {
        folder_id: String,
        paused: bool,
    },
    AddFolder {
        name: String,
        local_path: String,
        recipe: FolderRecipe,
        remote_url: Option<String>,
    },
    RemoveFolder {
        folder_id: String,
    },
    ListConflicts,
    GetConflictPreview {
        folder_id: String,
        original_path: String,
        conflict_copy_path: String,
    },
    ResolveConflict {
        conflict_id: i64,
        folder_id: String,
        original_path: String,
        conflict_copy_path: String,
        choice: ConflictResolutionChoice,
    },
    ListHistory {
        folder_id: String,
        limit: usize,
    },
    ListDeleted {
        folder_id: String,
        limit: usize,
    },
    RestoreFile {
        folder_id: String,
        commit_id: String,
        rel_path: String,
    },
    GetAccountStatus,
    #[serde(rename = "start_github_login")]
    StartGitHubLogin {
        client_id: String,
    },
    #[serde(rename = "complete_github_login")]
    CompleteGitHubLogin {
        client_id: String,
        prompt: DeviceCodePrompt,
    },
    DiscoverCloudFolders,
    JoinCloudFolder {
        name: String,
        local_path: String,
        remote_url: String,
        recipe: FolderRecipe,
        space_saver_depth: Option<u32>,
    },
    ReloadConfig,
    Shutdown,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FolderStatusDto {
    pub folder_id: String,
    pub name: String,
    pub local_path: String,
    pub recipe: FolderRecipe,
    pub health: FolderHealth,
    pub paused: bool,
    pub last_synced_utc: Option<String>,
    pub last_error: Option<String>,
    pub unresolved_conflicts: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConflictPreviewDto {
    pub is_binary: bool,
    pub local_preview: String,
    pub remote_preview: String,
    pub local_size_bytes: u64,
    pub remote_size_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccountStatusDto {
    pub signed_in: bool,
    pub username: Option<String>,
    pub email: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", content = "data", rename_all = "snake_case")]
pub enum IpcResponse {
    Pong,
    DoctorReport(PreflightReport),
    AccountStatus(AccountStatusDto),
    DevicePrompt(DeviceCodePrompt),
    CloudFolders(Vec<RemoteSyncedFolder>),
    StatusList(Vec<FolderStatusDto>),
    Conflicts(Vec<StoredConflict>),
    ConflictPreview(ConflictPreviewDto),
    History(Vec<HistoryEntry>),
    DeletedFiles(Vec<DeletedFileEntry>),
    Ok,
    Error(String),
}

pub async fn handle_ipc_stream<S, F, Fut>(stream: S, handler: F) -> Result<(), DaemonError>
where
    S: AsyncRead + AsyncWrite + Unpin,
    F: FnOnce(IpcRequest) -> Fut,
    Fut: std::future::Future<Output = IpcResponse>,
{
    let (reader, mut writer) = tokio::io::split(stream);
    let mut lines = BufReader::new(reader).lines();
    if let Some(line) = lines.next_line().await? {
        let resp = match serde_json::from_str::<IpcRequest>(&line) {
            Ok(req) => handler(req).await,
            Err(e) => IpcResponse::Error(format!("invalid request: {e}")),
        };
        let encoded =
            serde_json::to_string(&resp).map_err(|e| DaemonError::Ipc(e.to_string()))?;
        writer.write_all(encoded.as_bytes()).await?;
        writer.write_all(b"\n").await?;
        writer.flush().await?;
    }
    Ok(())
}

#[cfg(unix)]
pub fn bind_ipc_listener(socket_path: &Path) -> Result<tokio::net::UnixListener, DaemonError> {
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    if let Some(parent) = socket_path.parent() {
        fs::create_dir_all(parent)?;
    }
    if socket_path.exists() {
        let _ = fs::remove_file(socket_path);
    }
    let listener = tokio::net::UnixListener::bind(socket_path)?;
    fs::set_permissions(socket_path, fs::Permissions::from_mode(0o600))?;
    Ok(listener)
}

#[cfg(unix)]
pub async fn send_ipc_request(
    socket_path: &Path,
    req: &IpcRequest,
) -> Result<IpcResponse, DaemonError> {
    let mut stream = tokio::net::UnixStream::connect(socket_path).await?;
    send_over_stream(&mut stream, req).await
}

#[cfg(windows)]
pub async fn send_ipc_request(
    pipe_path: &Path,
    req: &IpcRequest,
) -> Result<IpcResponse, DaemonError> {
    let mut stream = tokio::net::windows::named_pipe::ClientOptions::new().open(pipe_path)?;
    send_over_stream(&mut stream, req).await
}

async fn send_over_stream<S: AsyncRead + AsyncWrite + Unpin>(
    stream: &mut S,
    req: &IpcRequest,
) -> Result<IpcResponse, DaemonError> {
    let payload = serde_json::to_string(req).map_err(|e| DaemonError::Ipc(e.to_string()))?;
    stream.write_all(payload.as_bytes()).await?;
    stream.write_all(b"\n").await?;
    stream.flush().await?;

    let mut lines = BufReader::new(stream).lines();
    let line = lines
        .next_line()
        .await?
        .ok_or_else(|| DaemonError::Ipc("daemon closed IPC connection".to_string()))?;
    serde_json::from_str(&line).map_err(|e| DaemonError::Ipc(e.to_string()))
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn roundtrips_ipc_ping_over_unix_socket() {
        let dir = tempdir().unwrap();
        let sock_path = dir.path().join("daemon.sock");
        let listener = bind_ipc_listener(&sock_path).unwrap();

        let server = tokio::spawn(async move {
            let (stream, _) = listener.accept().await.unwrap();
            handle_ipc_stream(stream, |req| async move {
                match req {
                    IpcRequest::Ping => IpcResponse::Pong,
                    _ => IpcResponse::Ok,
                }
            })
            .await
            .unwrap();
        });

        let resp = send_ipc_request(&sock_path, &IpcRequest::Ping)
            .await
            .unwrap();
        assert!(matches!(resp, IpcResponse::Pong));
        server.await.unwrap();
    }
}
