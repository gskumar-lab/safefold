use clap::{Parser, Subcommand, ValueEnum};
use std::path::PathBuf;
use sync_auth::{CredentialStore, GitHubClient, OsKeyringStore};
use sync_core::{
    init_folder, inspect_system_environment, list_deleted_files, list_history, resolve_conflict,
    sync_once, validate_candidate_folder, AppConfig, ConflictResolutionChoice, DeviceIdentity,
    FolderRecipe, SyncOptions, SyncedFolderConfig,
};
use sync_daemon::{
    config_file_path, ipc_socket_path, send_ipc_request, DaemonRunner, IpcRequest, IpcResponse,
};

#[derive(Parser)]
#[command(name = "safefold", version, about = "Diagnostic & headless CLI for SafeFold")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Clone, Copy, ValueEnum)]
enum RecipeArg {
    Notes,
    Finance,
    Books,
    General,
}

impl From<RecipeArg> for FolderRecipe {
    fn from(value: RecipeArg) -> Self {
        match value {
            RecipeArg::Notes => FolderRecipe::Notes,
            RecipeArg::Finance => FolderRecipe::FinanceLedgers,
            RecipeArg::Books => FolderRecipe::BooksEbooks,
            RecipeArg::General => FolderRecipe::General,
        }
    }
}

#[derive(Clone, Copy, ValueEnum)]
enum ChoiceArg {
    KeepMine,
    KeepTheirs,
    KeepBoth,
}

impl From<ChoiceArg> for ConflictResolutionChoice {
    fn from(value: ChoiceArg) -> Self {
        match value {
            ChoiceArg::KeepMine => ConflictResolutionChoice::KeepMine,
            ChoiceArg::KeepTheirs => ConflictResolutionChoice::KeepTheirs,
            ChoiceArg::KeepBoth => ConflictResolutionChoice::KeepBoth,
        }
    }
}

#[derive(Subcommand)]
enum Commands {
    /// Inspect system Git setup without modifying anything.
    Doctor,
    /// Run the background sync daemon.
    Daemon,
    /// Stop the running background sync daemon cleanly.
    Stop,
    /// Query live folder status from the running daemon.
    Status,
    /// Trigger an immediate sync on all folders via the running daemon.
    SyncAll,
    /// Sign in with GitHub using Device Flow OAuth and store credentials in OS Keyring.
    Login {
        #[arg(long)]
        client_id: String,
    },
    /// List cloud folders already managed by SafeFold on your GitHub account.
    Discover,
    /// Initialize and register a folder for continuous background syncing.
    Add {
        path: PathBuf,
        #[arg(long)]
        name: Option<String>,
        #[arg(long, value_enum, default_value_t = RecipeArg::General)]
        recipe: RecipeArg,
        #[arg(long)]
        remote: Option<String>,
        #[arg(long)]
        create_remote: bool,
    },
    /// Run a single one-shot sync cycle on a folder.
    Sync {
        path: PathBuf,
        #[arg(long)]
        remote: Option<String>,
        #[arg(long)]
        allow_mass_deletion: bool,
    },
    /// Show recent snapshots (Time Machine).
    History {
        path: PathBuf,
        #[arg(long, default_value_t = 15)]
        limit: usize,
    },
    /// List recently deleted files.
    Deleted {
        path: PathBuf,
        #[arg(long, default_value_t = 25)]
        limit: usize,
    },
    /// Resolve a simultaneous-edit conflict copy.
    Resolve {
        path: PathBuf,
        original: String,
        conflict_copy: String,
        #[arg(value_enum)]
        choice: ChoiceArg,
    },
}

fn default_identity() -> DeviceIdentity {
    let report = inspect_system_environment();
    let host = std::env::var("HOSTNAME")
        .or_else(|_| std::env::var("COMPUTERNAME"))
        .unwrap_or_else(|_| "MyDevice".to_string());
    DeviceIdentity {
        device_id: uuid::Uuid::new_v4().to_string(),
        device_name: host,
        author_name: report
            .detected_user_name
            .unwrap_or_else(|| "SafeFold User".to_string()),
        author_email: report
            .detected_user_email
            .unwrap_or_else(|| "safefold@users.noreply.local".to_string()),
    }
}

fn load_or_create_config(identity: &DeviceIdentity) -> Result<AppConfig, String> {
    let cfg_path = config_file_path();
    if cfg_path.exists() {
        AppConfig::load_from_path(&cfg_path).map_err(|e| e.user_message())
    } else {
        Ok(AppConfig {
            device: identity.clone(),
            folders: Vec::new(),
        })
    }
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    let identity = default_identity();

    let res: Result<(), String> = match cli.command {
        Commands::Doctor => {
            let report = inspect_system_environment();
            println!(
                "{}",
                serde_json::to_string_pretty(&report).expect("serialize report")
            );
            Ok(())
        }
        Commands::Daemon => DaemonRunner::default()
            .run_forever()
            .await
            .map_err(|e| e.to_string()),
        Commands::Stop => {
            let sock = ipc_socket_path();
            match send_ipc_request(&sock, &IpcRequest::Shutdown).await {
                Ok(IpcResponse::Ok) => {
                    println!("Background sync service stopped.");
                    Ok(())
                }
                Ok(other) => Err(format!("Unexpected daemon response: {other:?}")),
                Err(e) => Err(format!("Daemon is not running ({e})")),
            }
        }
        Commands::Status => {
            let sock = ipc_socket_path();
            match send_ipc_request(&sock, &IpcRequest::ListStatus).await {
                Ok(IpcResponse::StatusList(list)) => {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&list).expect("serialize status")
                    );
                    Ok(())
                }
                Ok(other) => Err(format!("Unexpected daemon response: {other:?}")),
                Err(e) => Err(format!("Daemon is not running ({e})")),
            }
        }
        Commands::SyncAll => {
            let sock = ipc_socket_path();
            match send_ipc_request(&sock, &IpcRequest::SyncNow { folder_id: None }).await {
                Ok(IpcResponse::Ok) => {
                    println!("All folders synced.");
                    Ok(())
                }
                Ok(IpcResponse::Error(msg)) => Err(msg),
                Ok(other) => Err(format!("Unexpected daemon response: {other:?}")),
                Err(e) => Err(format!("Daemon is not running ({e})")),
            }
        }
        Commands::Login { client_id } => {
            let gh = GitHubClient::new().map_err(|e| e.to_string()).unwrap();
            let prompt = gh
                .start_device_flow(&client_id)
                .await
                .map_err(|e| e.to_string());
            match prompt {
                Ok(p) => {
                    println!("Open {} and enter code: {}", p.verification_uri, p.user_code);
                    match gh.poll_device_token(&client_id, &p).await {
                        Ok(cred) => {
                            OsKeyringStore
                                .save(&cred)
                                .map_err(|e| e.to_string())
                                .map(|_| println!("Signed in as {} ({})", cred.username, cred.email))
                        }
                        Err(e) => Err(e.to_string()),
                    }
                }
                Err(e) => Err(e),
            }
        }
        Commands::Discover => {
            let cred = OsKeyringStore
                .load("github:default")
                .map_err(|e| e.to_string())
                .and_then(|opt| opt.ok_or_else(|| "Not signed in yet. Run `safefold login` first.".to_string()));
            match cred {
                Ok(c) => {
                    let gh = GitHubClient::new().map_err(|e| e.to_string()).unwrap();
                    match gh.list_safefold_repos(&c.access_token).await {
                        Ok(repos) => {
                            println!(
                                "{}",
                                serde_json::to_string_pretty(&repos).expect("serialize repos")
                            );
                            Ok(())
                        }
                        Err(e) => Err(e.to_string()),
                    }
                }
                Err(e) => Err(e),
            }
        }
        Commands::Add {
            path,
            name,
            recipe,
            remote,
            create_remote,
        } => {
            let folder_name = name.unwrap_or_else(|| {
                path.file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("My Folder")
                    .to_string()
            });
            let mut app_cfg = match load_or_create_config(&identity) {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("Error: {e}");
                    std::process::exit(1);
                }
            };
            let home = sync_core::preflight::home_dir_from_env();
            if let Err(e) = validate_candidate_folder(&path, &app_cfg.folders, home.as_deref(), false) {
                eprintln!("Error: {}", e.user_message());
                std::process::exit(1);
            }

            let mut resolved_remote = remote;
            if create_remote && resolved_remote.is_none() {
                let cred = OsKeyringStore
                    .load("github:default")
                    .map_err(|e| e.to_string())
                    .and_then(|opt| opt.ok_or_else(|| "Run `safefold login` before --create-remote".to_string()));
                match cred {
                    Ok(c) => {
                        let gh = GitHubClient::new().map_err(|e| e.to_string()).unwrap();
                        let slug = format!(
                            "safefold-{}",
                            folder_name.to_lowercase().replace(' ', "-")
                        );
                        match gh
                            .create_private_repo(&c.access_token, &slug, "Managed by SafeFold")
                            .await
                        {
                            Ok(created) => {
                                println!("Created private cloud backup: {}", created.clone_url);
                                resolved_remote = Some(created.clone_url);
                            }
                            Err(e) => {
                                eprintln!("Error: {e}");
                                std::process::exit(1);
                            }
                        }
                    }
                    Err(e) => {
                        eprintln!("Error: {e}");
                        std::process::exit(1);
                    }
                }
            }

            let folder_cfg =
                SyncedFolderConfig::new(folder_name, path, resolved_remote, recipe.into());
            let out = init_folder(&folder_cfg, &app_cfg.device).map_err(|e| e.user_message());
            if out.is_ok() {
                app_cfg.folders.push(folder_cfg);
                if let Err(e) = app_cfg.save_to_path(&config_file_path()) {
                    eprintln!("Error: {}", e.user_message());
                    std::process::exit(1);
                }
                let _ = send_ipc_request(&ipc_socket_path(), &IpcRequest::ReloadConfig).await;
                println!("Folder added and ready for syncing.");
            }
            out
        }
        Commands::Sync {
            path,
            remote,
            allow_mass_deletion,
        } => {
            let folder_name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("Folder")
                .to_string();
            let cfg = SyncedFolderConfig::new(folder_name, path, remote, FolderRecipe::General);
            let opts = SyncOptions {
                allow_mass_deletion,
                ..Default::default()
            };
            let cred = OsKeyringStore.load("github:default").ok().flatten();
            sync_once(&cfg, &identity, cred.as_ref(), &opts)
                .map(|out| {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&out).expect("serialize outcome")
                    );
                })
                .map_err(|e| e.user_message())
        }
        Commands::History { path, limit } => list_history(&path, limit)
            .map(|items| {
                for item in items {
                    println!(
                        "{} | {} | {} | {:?}",
                        item.timestamp_utc.format("%Y-%m-%d %H:%M"),
                        item.author_name,
                        item.summary,
                        item.changed_files
                    );
                }
            })
            .map_err(|e| e.user_message()),
        Commands::Deleted { path, limit } => list_deleted_files(&path, limit)
            .map(|items| {
                for item in items {
                    println!(
                        "{} | deleted at {} (snapshot {})",
                        item.path,
                        item.deleted_at_utc.format("%Y-%m-%d %H:%M"),
                        &item.commit_id[..8.min(item.commit_id.len())]
                    );
                }
            })
            .map_err(|e| e.user_message()),
        Commands::Resolve {
            path,
            original,
            conflict_copy,
            choice,
        } => resolve_conflict(&path, &identity, &original, &conflict_copy, choice.into())
            .map_err(|e| e.user_message()),
    };

    if let Err(err) = res {
        eprintln!("Error: {err}");
        std::process::exit(1);
    }
}
