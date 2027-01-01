use ksni::TrayMethods;
use std::process::Command;
use std::sync::{Arc, RwLock};
use std::time::Duration;
use sync_daemon::{
    ipc_socket_path, send_ipc_request, FolderHealth, FolderStatusDto, IpcRequest, IpcResponse,
};

#[derive(Debug, Clone, Default)]
struct TraySnapshot {
    daemon_online: bool,
    folders: Vec<FolderStatusDto>,
    unresolved_conflicts: usize,
}

impl TraySnapshot {
    fn summary_text(&self) -> String {
        if !self.daemon_online {
            return "SafeFold — Background service offline".to_string();
        }
        if self.unresolved_conflicts > 0 {
            return format!(
                "SafeFold — {} simultaneous edit(s) to review",
                self.unresolved_conflicts
            );
        }
        if self.folders.is_empty() {
            return "SafeFold — Ready (no folders added yet)".to_string();
        }
        if self
            .folders
            .iter()
            .any(|f| f.health == FolderHealth::NeedsAttention)
        {
            return "SafeFold — Needs attention".to_string();
        }
        if self.folders.iter().any(|f| f.health == FolderHealth::Syncing) {
            return "SafeFold — Syncing...".to_string();
        }
        if self.folders.iter().all(|f| f.paused) {
            return "SafeFold — Paused".to_string();
        }
        format!("SafeFold — All synced ({} folders)", self.folders.len())
    }

    fn icon_name(&self) -> String {
        if !self.daemon_online || self.unresolved_conflicts > 0 {
            return "dialog-warning".to_string();
        }
        if self
            .folders
            .iter()
            .any(|f| f.health == FolderHealth::NeedsAttention)
        {
            return "dialog-warning".to_string();
        }
        if self.folders.iter().any(|f| f.health == FolderHealth::Syncing) {
            return "emblem-synchronizing".to_string();
        }
        if !self.folders.is_empty() && self.folders.iter().all(|f| f.paused) {
            return "media-playback-pause".to_string();
        }
        "emblem-default".to_string()
    }
}

struct SafeFoldTray {
    state: Arc<RwLock<TraySnapshot>>,
    rt: tokio::runtime::Handle,
}

impl ksni::Tray for SafeFoldTray {
    fn id(&self) -> String {
        "safefold-tray".to_string()
    }

    fn title(&self) -> String {
        "SafeFold".to_string()
    }

    fn icon_name(&self) -> String {
        self.state.read().unwrap().icon_name()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        let summary = self.state.read().unwrap().summary_text();
        ksni::ToolTip {
            title: "SafeFold".to_string(),
            description: summary,
            icon_name: self.icon_name(),
            icon_pixmap: Vec::new(),
        }
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        let snap = self.state.read().unwrap().clone();
        vec![
            StandardItem {
                label: snap.summary_text(),
                enabled: false,
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Open SafeFold".to_string(),
                activate: Box::new(|_| {
                    let _ = Command::new("safefold-desktop").spawn();
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Sync All Now".to_string(),
                enabled: snap.daemon_online,
                activate: Box::new(|this: &mut Self| {
                    let rt = this.rt.clone();
                    rt.spawn(async {
                        let _ = send_ipc_request(
                            &ipc_socket_path(),
                            &IpcRequest::SyncNow { folder_id: None },
                        )
                        .await;
                    });
                }),
                ..Default::default()
            }
            .into(),
            MenuItem::Separator,
            StandardItem {
                label: "Hide Tray Icon".to_string(),
                activate: Box::new(|_| std::process::exit(0)),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Stop Sync & Quit".to_string(),
                activate: Box::new(|this: &mut Self| {
                    let rt = this.rt.clone();
                    rt.spawn(async {
                        let _ = send_ipc_request(&ipc_socket_path(), &IpcRequest::Shutdown).await;
                        std::process::exit(0);
                    });
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

#[tokio::main]
async fn main() {
    let state = Arc::new(RwLock::new(TraySnapshot::default()));
    let tray = SafeFoldTray {
        state: state.clone(),
        rt: tokio::runtime::Handle::current(),
    };

    let handle = tray
        .spawn()
        .await
        .expect("StatusNotifierItem D-Bus session available");

    loop {
        let sock = ipc_socket_path();
        let next = match send_ipc_request(&sock, &IpcRequest::ListStatus).await {
            Ok(IpcResponse::StatusList(folders)) => {
                let conflicts = folders.iter().map(|f| f.unresolved_conflicts).sum();
                TraySnapshot {
                    daemon_online: true,
                    folders,
                    unresolved_conflicts: conflicts,
                }
            }
            _ => TraySnapshot::default(),
        };

        *state.write().unwrap() = next;
        handle.update(|_| {}).await;
        tokio::time::sleep(Duration::from_secs(3)).await;
    }
}
