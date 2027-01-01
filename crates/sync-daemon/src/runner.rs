use crate::error::DaemonError;
use crate::ipc::{
    handle_ipc_stream, AccountStatusDto, ConflictPreviewDto, FolderStatusDto, IpcRequest,
    IpcResponse,
};
use crate::notify::{DesktopNotifier, NotificationDispatcher};
use crate::paths::{config_file_path, ipc_socket_path, state_db_path};
use crate::poller::{check_remote_tip, RemotePollDecision};
use crate::state::{FolderHealth, RepoRuntimeState, StateStore};
use notify::{Event, RecommendedWatcher, RecursiveMode, Watcher};
use std::collections::HashMap;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};
use sync_auth::{CredentialStore, GitHubClient, OsKeyringStore, StoredCredential};
use sync_core::{
    clone_from_remote, collect_lfs_pointers_in_dir, init_folder, inspect_system_environment,
    list_deleted_files, list_history, resolve_conflict, restore_file_version, sync_once,
    validate_candidate_folder, AppConfig, DebounceTracker, SyncOptions, SyncedFolderConfig,
};
use sync_lfs::LfsHttpClient;
use tokio::sync::{mpsc, Mutex};

struct FolderRuntime {
    debouncer: DebounceTracker,
    last_polled_at: Instant,
    sync_lock: Arc<Mutex<()>>,
}

pub struct DaemonRunner {
    config_path: PathBuf,
    state_path: PathBuf,
    socket_path: PathBuf,
}

impl Default for DaemonRunner {
    fn default() -> Self {
        Self {
            config_path: config_file_path(),
            state_path: state_db_path(),
            socket_path: ipc_socket_path(),
        }
    }
}

impl DaemonRunner {
    pub fn new(config_path: PathBuf, state_path: PathBuf, socket_path: PathBuf) -> Self {
        Self {
            config_path,
            state_path,
            socket_path,
        }
    }

    pub async fn run_forever(&self) -> Result<(), DaemonError> {
        let mut config = self.load_or_default_config()?;
        let state_store = Arc::new(Mutex::new(StateStore::open(&self.state_path)?));
        let notifier = Arc::new(Mutex::new(NotificationDispatcher::new(
            DesktopNotifier,
            Duration::from_secs(3600),
        )));
        let github = GitHubClient::new().ok();

        let (fs_tx, mut fs_rx) = mpsc::unbounded_channel::<PathBuf>();
        let mut watcher = build_watcher(fs_tx)?;
        let mut runtimes = setup_runtimes(&config, &mut watcher);

        let (cmd_tx, mut cmd_rx) =
            mpsc::unbounded_channel::<(IpcRequest, tokio::sync::oneshot::Sender<IpcResponse>)>();

        #[cfg(unix)]
        {
            let listener = crate::ipc::bind_ipc_listener(&self.socket_path)?;
            let tx_outer = cmd_tx.clone();
            tokio::spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    let tx = tx_outer.clone();
                    tokio::spawn(async move {
                        let _ = handle_ipc_stream(stream, move |req| async move {
                            let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
                            if tx.send((req, resp_tx)).is_err() {
                                return IpcResponse::Error("daemon shutting down".into());
                            }
                            resp_rx
                                .await
                                .unwrap_or_else(|_| IpcResponse::Error("request dropped".into()))
                        })
                        .await;
                    });
                }
            });
        }

        #[cfg(windows)]
        {
            let pipe_path = self.socket_path.clone();
            let tx_outer = cmd_tx.clone();
            tokio::spawn(async move {
                use tokio::net::windows::named_pipe::ServerOptions;
                let mut server = match ServerOptions::new()
                    .first_pipe_instance(true)
                    .create(&pipe_path)
                {
                    Ok(s) => s,
                    Err(_) => return,
                };
                loop {
                    if server.connect().await.is_err() {
                        break;
                    }
                    let connected = server;
                    server = match ServerOptions::new().create(&pipe_path) {
                        Ok(s) => s,
                        Err(_) => break,
                    };
                    let tx = tx_outer.clone();
                    tokio::spawn(async move {
                        let _ = handle_ipc_stream(connected, move |req| async move {
                            let (resp_tx, resp_rx) = tokio::sync::oneshot::channel();
                            if tx.send((req, resp_tx)).is_err() {
                                return IpcResponse::Error("daemon shutting down".into());
                            }
                            resp_rx
                                .await
                                .unwrap_or_else(|_| IpcResponse::Error("request dropped".into()))
                        })
                        .await;
                    });
                }
            });
        }

        let mut tick = tokio::time::interval(Duration::from_secs(1));

        loop {
            tokio::select! {
                Some(changed_path) = fs_rx.recv() => {
                    let now = Instant::now();
                    for folder in &config.folders {
                        if folder.paused {
                            continue;
                        }
                        if let Ok(rel) = changed_path.strip_prefix(&folder.local_path) {
                            if let Some(rel_str) = rel.to_str() {
                                if let Some(rt) = runtimes.get_mut(&folder.id) {
                                    rt.debouncer.record_event(rel_str, now);
                                }
                            }
                        }
                    }
                }
                Some((req, reply)) = cmd_rx.recv() => {
                    let is_shutdown = matches!(req, IpcRequest::Shutdown);
                    let resp = self.handle_ipc_command(
                        req,
                        &mut config,
                        &mut watcher,
                        &mut runtimes,
                        &state_store,
                        &notifier,
                        github.as_ref(),
                    ).await;
                    let _ = reply.send(resp);
                    if is_shutdown {
                        let _ = std::fs::remove_file(&self.socket_path);
                        return Ok(());
                    }
                }
                _ = tick.tick() => {
                    let now = Instant::now();
                    let cred = load_default_credential();

                    for folder in &config.folders {
                        if folder.paused {
                            continue;
                        }
                        let Some(rt) = runtimes.get_mut(&folder.id) else {
                            continue;
                        };

                        let debounce_ready = rt.debouncer.should_flush(now);
                        let poll_due = now.duration_since(rt.last_polled_at)
                            >= Duration::from_secs(folder.poll_interval_secs.max(15));

                        if debounce_ready {
                            let _ = rt.debouncer.take_pending();
                            rt.last_polled_at = now;
                            self.execute_folder_sync(
                                folder,
                                &config,
                                &rt.sync_lock,
                                cred.as_ref(),
                                &state_store,
                                &notifier,
                            ).await;
                        } else if poll_due {
                            rt.last_polled_at = now;
                            let needs_fetch = match &folder.remote_url {
                                Some(url) => {
                                    let existing = state_store.lock().await.get_repo_state(&folder.id).ok().flatten();
                                    let etag = existing.as_ref().and_then(|s| s.last_etag.as_deref());
                                    let sha = existing.as_ref().and_then(|s| s.last_remote_sha.as_deref());
                                    match check_remote_tip(
                                        &folder.local_path,
                                        url,
                                        &folder.branch,
                                        etag,
                                        sha,
                                        cred.as_ref(),
                                        github.as_ref(),
                                    ).await {
                                        RemotePollDecision::Unchanged => false,
                                        RemotePollDecision::Changed { next_sha, next_etag } => {
                                            if let Ok(store) = Ok::<_, DaemonError>(state_store.lock().await) {
                                                if let Ok(Some(mut st)) = store.get_repo_state(&folder.id) {
                                                    if next_sha.is_some() { st.last_remote_sha = next_sha; }
                                                    if next_etag.is_some() { st.last_etag = next_etag; }
                                                    let _ = store.upsert_repo_state(&st);
                                                }
                                            }
                                            true
                                        }
                                    }
                                }
                                None => false,
                            };

                            if needs_fetch {
                                self.execute_folder_sync(
                                    folder,
                                    &config,
                                    &rt.sync_lock,
                                    cred.as_ref(),
                                    &state_store,
                                    &notifier,
                                ).await;
                            }
                        }
                    }
                }
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn handle_ipc_command(
        &self,
        req: IpcRequest,
        config: &mut AppConfig,
        watcher: &mut RecommendedWatcher,
        runtimes: &mut HashMap<String, FolderRuntime>,
        state_store: &Arc<Mutex<StateStore>>,
        notifier: &Arc<Mutex<NotificationDispatcher<DesktopNotifier>>>,
        _github: Option<&GitHubClient>,
    ) -> IpcResponse {
        match req {
            IpcRequest::Ping => IpcResponse::Pong,
            IpcRequest::Doctor => IpcResponse::DoctorReport(inspect_system_environment()),
            IpcRequest::ListStatus => {
                let store = state_store.lock().await;
                let mut list = Vec::with_capacity(config.folders.len());
                for f in &config.folders {
                    let st = store.get_repo_state(&f.id).ok().flatten();
                    let conflicts = store
                        .list_unresolved_conflicts(Some(&f.id))
                        .map(|c| c.len())
                        .unwrap_or(0);
                    list.push(FolderStatusDto {
                        folder_id: f.id.clone(),
                        name: f.name.clone(),
                        local_path: f.local_path.display().to_string(),
                        recipe: f.recipe,
                        health: if f.paused {
                            FolderHealth::Paused
                        } else {
                            st.as_ref().map(|s| s.health).unwrap_or(FolderHealth::Synced)
                        },
                        paused: f.paused,
                        last_synced_utc: st.as_ref().and_then(|s| s.last_synced_utc.clone()),
                        last_error: st.and_then(|s| s.last_error),
                        unresolved_conflicts: conflicts,
                    });
                }
                IpcResponse::StatusList(list)
            }
            IpcRequest::AddFolder {
                name,
                local_path,
                recipe,
                remote_url,
            } => {
                let path = PathBuf::from(local_path);
                let home = sync_core::preflight::home_dir_from_env();
                if let Err(e) =
                    validate_candidate_folder(&path, &config.folders, home.as_deref(), false)
                {
                    return IpcResponse::Error(e.user_message());
                }
                let folder_cfg = SyncedFolderConfig::new(name, path, remote_url, recipe);
                if let Err(e) = init_folder(&folder_cfg, &config.device) {
                    return IpcResponse::Error(e.user_message());
                }
                config.folders.push(folder_cfg.clone());
                if let Err(e) = config.save_to_path(&self.config_path) {
                    return IpcResponse::Error(e.user_message());
                }
                *runtimes = setup_runtimes(config, watcher);
                let cred = load_default_credential();
                if let Some(rt) = runtimes.get(&folder_cfg.id) {
                    self.execute_folder_sync(
                        &folder_cfg,
                        config,
                        &rt.sync_lock,
                        cred.as_ref(),
                        state_store,
                        notifier,
                    )
                    .await;
                }
                IpcResponse::Ok
            }
            IpcRequest::RemoveFolder { folder_id } => {
                let before = config.folders.len();
                config.folders.retain(|f| f.id != folder_id);
                if config.folders.len() == before {
                    return IpcResponse::Error(format!("unknown folder id: {folder_id}"));
                }
                let _ = config.save_to_path(&self.config_path);
                *runtimes = setup_runtimes(config, watcher);
                IpcResponse::Ok
            }
            IpcRequest::ListConflicts => {
                let store = state_store.lock().await;
                match store.list_unresolved_conflicts(None) {
                    Ok(items) => IpcResponse::Conflicts(items),
                    Err(e) => IpcResponse::Error(e.to_string()),
                }
            }
            IpcRequest::GetConflictPreview {
                folder_id,
                original_path,
                conflict_copy_path,
            } => {
                let Some(folder) = config.folders.iter().find(|f| f.id == folder_id) else {
                    return IpcResponse::Error("unknown folder".to_string());
                };
                let orig_abs = folder.local_path.join(&original_path);
                let copy_abs = folder.local_path.join(&conflict_copy_path);
                let local_bytes = fs::read(&orig_abs).unwrap_or_default();
                let remote_bytes = fs::read(&copy_abs).unwrap_or_default();
                let is_binary = std::str::from_utf8(&local_bytes).is_err()
                    || std::str::from_utf8(&remote_bytes).is_err();
                let preview = |bytes: &[u8]| -> String {
                    if is_binary {
                        format!("[Binary file • {} bytes]", bytes.len())
                    } else {
                        String::from_utf8_lossy(&bytes[..bytes.len().min(8192)]).to_string()
                    }
                };
                IpcResponse::ConflictPreview(ConflictPreviewDto {
                    is_binary,
                    local_preview: preview(&local_bytes),
                    remote_preview: preview(&remote_bytes),
                    local_size_bytes: local_bytes.len() as u64,
                    remote_size_bytes: remote_bytes.len() as u64,
                })
            }
            IpcRequest::ResolveConflict {
                conflict_id,
                folder_id,
                original_path,
                conflict_copy_path,
                choice,
            } => {
                let Some(folder) = config.folders.iter().find(|f| f.id == folder_id) else {
                    return IpcResponse::Error("unknown folder".to_string());
                };
                if let Err(e) = resolve_conflict(
                    &folder.local_path,
                    &config.device,
                    &original_path,
                    &conflict_copy_path,
                    choice,
                ) {
                    return IpcResponse::Error(e.user_message());
                }
                let _ = state_store.lock().await.mark_conflict_resolved(conflict_id);
                IpcResponse::Ok
            }
            IpcRequest::ListHistory { folder_id, limit } => {
                let Some(folder) = config.folders.iter().find(|f| f.id == folder_id) else {
                    return IpcResponse::Error("unknown folder".to_string());
                };
                match list_history(&folder.local_path, limit) {
                    Ok(items) => IpcResponse::History(items),
                    Err(e) => IpcResponse::Error(e.user_message()),
                }
            }
            IpcRequest::ListDeleted { folder_id, limit } => {
                let Some(folder) = config.folders.iter().find(|f| f.id == folder_id) else {
                    return IpcResponse::Error("unknown folder".to_string());
                };
                match list_deleted_files(&folder.local_path, limit) {
                    Ok(items) => IpcResponse::DeletedFiles(items),
                    Err(e) => IpcResponse::Error(e.user_message()),
                }
            }
            IpcRequest::RestoreFile {
                folder_id,
                commit_id,
                rel_path,
            } => {
                let Some(folder) = config.folders.iter().find(|f| f.id == folder_id) else {
                    return IpcResponse::Error("unknown folder".to_string());
                };
                match restore_file_version(&folder.local_path, &commit_id, &rel_path, &config.device)
                {
                    Ok(()) => IpcResponse::Ok,
                    Err(e) => IpcResponse::Error(e.user_message()),
                }
            }
            IpcRequest::GetAccountStatus => match load_default_credential() {
                Some(c) => IpcResponse::AccountStatus(AccountStatusDto {
                    signed_in: true,
                    username: Some(c.username),
                    email: Some(c.email),
                }),
                None => IpcResponse::AccountStatus(AccountStatusDto {
                    signed_in: false,
                    username: None,
                    email: None,
                }),
            },
            IpcRequest::StartGitHubLogin { client_id } => {
                let Ok(gh) = GitHubClient::new() else {
                    return IpcResponse::Error("could not initialize HTTP client".to_string());
                };
                match gh.start_device_flow(&client_id).await {
                    Ok(prompt) => IpcResponse::DevicePrompt(prompt),
                    Err(e) => IpcResponse::Error(e.to_string()),
                }
            }
            IpcRequest::CompleteGitHubLogin { client_id, prompt } => {
                let Ok(gh) = GitHubClient::new() else {
                    return IpcResponse::Error("could not initialize HTTP client".to_string());
                };
                match gh.poll_device_token(&client_id, &prompt).await {
                    Ok(cred) => {
                        if let Err(e) = OsKeyringStore.save(&cred) {
                            return IpcResponse::Error(e.to_string());
                        }
                        config.device.author_name = cred.username.clone();
                        config.device.author_email = cred.email.clone();
                        let _ = config.save_to_path(&self.config_path);
                        IpcResponse::AccountStatus(AccountStatusDto {
                            signed_in: true,
                            username: Some(cred.username),
                            email: Some(cred.email),
                        })
                    }
                    Err(e) => IpcResponse::Error(e.to_string()),
                }
            }
            IpcRequest::DiscoverCloudFolders => {
                let Some(cred) = load_default_credential() else {
                    return IpcResponse::Error("Sign in with GitHub first.".to_string());
                };
                let Ok(gh) = GitHubClient::new() else {
                    return IpcResponse::Error("could not initialize HTTP client".to_string());
                };
                match gh.list_safefold_repos(&cred.access_token).await {
                    Ok(repos) => IpcResponse::CloudFolders(repos),
                    Err(e) => IpcResponse::Error(e.to_string()),
                }
            }
            IpcRequest::JoinCloudFolder {
                name,
                local_path,
                remote_url,
                recipe,
                space_saver_depth,
            } => {
                let path = PathBuf::from(local_path);
                let home = sync_core::preflight::home_dir_from_env();
                if let Err(e) =
                    validate_candidate_folder(&path, &config.folders, home.as_deref(), false)
                {
                    return IpcResponse::Error(e.user_message());
                }
                let mut folder_cfg =
                    SyncedFolderConfig::new(name, path, Some(remote_url.clone()), recipe);
                folder_cfg.space_saver_depth = space_saver_depth;
                let cred = load_default_credential();
                if let Err(e) =
                    clone_from_remote(&folder_cfg, &config.device, &remote_url, cred.as_ref())
                {
                    return IpcResponse::Error(e.user_message());
                }
                config.folders.push(folder_cfg);
                if let Err(e) = config.save_to_path(&self.config_path) {
                    return IpcResponse::Error(e.user_message());
                }
                *runtimes = setup_runtimes(config, watcher);
                IpcResponse::Ok
            }
            IpcRequest::PauseFolder { folder_id, paused } => {
                if let Some(f) = config.folders.iter_mut().find(|f| f.id == folder_id) {
                    f.paused = paused;
                    let _ = config.save_to_path(&self.config_path);
                    IpcResponse::Ok
                } else {
                    IpcResponse::Error(format!("unknown folder id: {folder_id}"))
                }
            }
            IpcRequest::SyncNow { folder_id } => {
                let cred = load_default_credential();
                for f in &config.folders {
                    if let Some(target) = &folder_id {
                        if &f.id != target {
                            continue;
                        }
                    }
                    if let Some(rt) = runtimes.get(&f.id) {
                        self.execute_folder_sync(
                            f,
                            config,
                            &rt.sync_lock,
                            cred.as_ref(),
                            state_store,
                            notifier,
                        )
                        .await;
                    }
                }
                IpcResponse::Ok
            }
            IpcRequest::ReloadConfig => match self.load_or_default_config() {
                Ok(next) => {
                    *config = next;
                    *runtimes = setup_runtimes(config, watcher);
                    IpcResponse::Ok
                }
                Err(e) => IpcResponse::Error(e.to_string()),
            },
            IpcRequest::Shutdown => IpcResponse::Ok,
        }
    }

    async fn execute_folder_sync(
        &self,
        folder: &SyncedFolderConfig,
        config: &AppConfig,
        sync_lock: &Arc<Mutex<()>>,
        cred: Option<&StoredCredential>,
        state_store: &Arc<Mutex<StateStore>>,
        notifier: &Arc<Mutex<NotificationDispatcher<DesktopNotifier>>>,
    ) {
        let _guard = sync_lock.lock().await;

        let folder_clone = folder.clone();
        let identity = config.device.clone();
        let cred_clone = cred.cloned();
        let res = tokio::task::spawn_blocking(move || {
            sync_once(&folder_clone, &identity, cred_clone.as_ref(), &SyncOptions::default())
        })
        .await;

        let now = Instant::now();
        if let Ok(Ok(ref outcome)) = res {
            if folder.auto_lfs {
                if let (Some(url), Ok(lfs)) = (&folder.remote_url, LfsHttpClient::new()) {
                    if url.starts_with("https://") || url.starts_with("http://") {
                        let ptrs = collect_lfs_pointers_in_dir(&folder.local_path);
                        let auth = cred.map(|c| (c.username.as_str(), c.access_token.as_str()));
                        let git_dir = folder.local_path.join(".git");
                        if !ptrs.is_empty() {
                            let _ = lfs.upload_objects(url, auth, &git_dir, &ptrs).await;
                            if outcome.fast_forwarded || outcome.merged_cleanly {
                                let _ = lfs.download_objects(url, auth, &git_dir, &ptrs).await;
                            }
                        }
                    }
                }
            }
        }
        let store = state_store.lock().await;
        let prev = store.get_repo_state(&folder.id).ok().flatten();

        match res {
            Ok(Ok(outcome)) => {
                for conflict in &outcome.conflicts_created {
                    let _ = store.record_conflict(&folder.id, conflict);
                }
                if !outcome.conflicts_created.is_empty() {
                    notifier.lock().await.notify_conflict(
                        &folder.name,
                        outcome.conflicts_created.len(),
                        now,
                    );
                } else {
                    notifier.lock().await.clear_issue(&folder.id, &folder.name);
                }

                let next = RepoRuntimeState {
                    folder_id: folder.id.clone(),
                    health: FolderHealth::Synced,
                    last_synced_utc: Some(StateStore::now_utc_string()),
                    last_etag: prev.as_ref().and_then(|s| s.last_etag.clone()),
                    last_remote_sha: prev.as_ref().and_then(|s| s.last_remote_sha.clone()),
                    last_error: None,
                    consecutive_failures: 0,
                };
                let _ = store.upsert_repo_state(&next);
            }
            Ok(Err(sync_err)) => {
                let msg = sync_err.user_message();
                notifier
                    .lock()
                    .await
                    .notify_issue(&folder.id, &folder.name, &msg, now);

                let failures = prev.as_ref().map(|s| s.consecutive_failures + 1).unwrap_or(1);
                let next = RepoRuntimeState {
                    folder_id: folder.id.clone(),
                    health: FolderHealth::NeedsAttention,
                    last_synced_utc: prev.as_ref().and_then(|s| s.last_synced_utc.clone()),
                    last_etag: prev.as_ref().and_then(|s| s.last_etag.clone()),
                    last_remote_sha: prev.as_ref().and_then(|s| s.last_remote_sha.clone()),
                    last_error: Some(msg),
                    consecutive_failures: failures,
                };
                let _ = store.upsert_repo_state(&next);
            }
            Err(join_err) => {
                let next = RepoRuntimeState {
                    folder_id: folder.id.clone(),
                    health: FolderHealth::NeedsAttention,
                    last_synced_utc: prev.as_ref().and_then(|s| s.last_synced_utc.clone()),
                    last_etag: prev.as_ref().and_then(|s| s.last_etag.clone()),
                    last_remote_sha: prev.as_ref().and_then(|s| s.last_remote_sha.clone()),
                    last_error: Some(format!("sync task panicked: {join_err}")),
                    consecutive_failures: prev.map(|s| s.consecutive_failures + 1).unwrap_or(1),
                };
                let _ = store.upsert_repo_state(&next);
            }
        }
    }

    fn load_or_default_config(&self) -> Result<AppConfig, DaemonError> {
        if self.config_path.exists() {
            Ok(AppConfig::load_from_path(&self.config_path)?)
        } else {
            let report = sync_core::inspect_system_environment();
            let host = std::env::var("HOSTNAME").unwrap_or_else(|_| "MyLinuxPC".to_string());
            let cfg = AppConfig {
                device: sync_core::DeviceIdentity {
                    device_id: uuid_like_id(),
                    device_name: host,
                    author_name: report
                        .detected_user_name
                        .unwrap_or_else(|| "SafeFold User".to_string()),
                    author_email: report
                        .detected_user_email
                        .unwrap_or_else(|| "safefold@users.noreply.local".to_string()),
                },
                folders: Vec::new(),
            };
            cfg.save_to_path(&self.config_path)?;
            Ok(cfg)
        }
    }
}

fn uuid_like_id() -> String {
    format!("dev-{}", std::process::id())
}

fn load_default_credential() -> Option<StoredCredential> {
    OsKeyringStore.load("github:default").ok().flatten()
}

fn build_watcher(tx: mpsc::UnboundedSender<PathBuf>) -> Result<RecommendedWatcher, DaemonError> {
    let watcher = notify::recommended_watcher(move |res: Result<Event, notify::Error>| {
        if let Ok(ev) = res {
            for p in ev.paths {
                let _ = tx.send(p);
            }
        }
    })?;
    Ok(watcher)
}

fn setup_runtimes(
    config: &AppConfig,
    watcher: &mut RecommendedWatcher,
) -> HashMap<String, FolderRuntime> {
    let mut map = HashMap::new();
    let now = Instant::now();
    for f in &config.folders {
        if !f.paused && f.local_path.exists() {
            let _ = watcher.watch(&f.local_path, RecursiveMode::Recursive);
        }
        map.insert(
            f.id.clone(),
            FolderRuntime {
                debouncer: DebounceTracker::new(
                    Duration::from_secs(f.debounce_secs.max(2)),
                    Duration::from_secs(30),
                ),
                last_polled_at: now,
                sync_lock: Arc::new(Mutex::new(())),
            },
        );
    }
    map
}
