use std::fs;
use sync_core::{
    init_folder, sync_once, DeviceIdentity, FolderRecipe, SyncError, SyncOptions,
    SyncedFolderConfig,
};
use tempfile::tempdir;

fn dev_id() -> DeviceIdentity {
    DeviceIdentity {
        device_id: "dev-chaos".into(),
        device_name: "ChaosBox".into(),
        author_name: "Tester".into(),
        author_email: "tester@example.com".into(),
    }
}

#[test]
fn missing_synced_folder_pauses_safely_without_panicking() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("vanished");
    let cfg = SyncedFolderConfig::new("Notes", dir.clone(), None, FolderRecipe::Notes);

    let err = sync_once(&cfg, &dev_id(), None, &SyncOptions::default()).unwrap_err();
    assert!(matches!(err, SyncError::FolderMissing(_)));
}

#[test]
fn blocks_case_collision_and_windows_reserved_filenames_before_commit() {
    let tmp = tempdir().unwrap();
    let dir = tmp.path().join("notes");
    let cfg = SyncedFolderConfig::new("Notes", dir.clone(), None, FolderRecipe::Notes);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("Todo.md"), "first\n").unwrap();
    init_folder(&cfg, &dev_id()).unwrap();

    // Case collision with tracked Todo.md.
    fs::write(dir.join("todo.md"), "second\n").unwrap();
    let err = sync_once(&cfg, &dev_id(), None, &SyncOptions::default()).unwrap_err();
    assert!(matches!(err, SyncError::CaseCollision { .. }));
    fs::remove_file(dir.join("todo.md")).unwrap();

    // Windows reserved device name.
    fs::write(dir.join("CON.md"), "bad\n").unwrap();
    let err2 = sync_once(&cfg, &dev_id(), None, &SyncOptions::default()).unwrap_err();
    assert!(matches!(err2, SyncError::InvalidPortableFilename { .. }));
}

#[test]
fn sync_prunes_old_backup_refs_beyond_retention_limit() {
    let tmp = tempdir().unwrap();
    let mut bare_opts = git2::RepositoryInitOptions::new();
    bare_opts.bare(true);
    bare_opts.initial_head("main");
    let remote_path = tmp.path().join("remote.git");
    git2::Repository::init_opts(&remote_path, &bare_opts).unwrap();
    let remote_url = format!("file://{}", remote_path.display());

    let dir = tmp.path().join("notes");
    let mut cfg = SyncedFolderConfig::new("Notes", dir.clone(), Some(remote_url), FolderRecipe::Notes);
    cfg.backup_retention_count = 2;
    fs::create_dir_all(&dir).unwrap();
    init_folder(&cfg, &dev_id()).unwrap();

    // Seed 5 synthetic backup refs with distinct timestamps.
    {
        let repo = git2::Repository::open(&dir).unwrap();
        let head_oid = repo.head().unwrap().target().unwrap();
        for i in 1..=5 {
            let name = format!("refs/safefold/backups/20270101T10000{i}Z");
            repo.reference(&name, head_oid, true, "test backup").unwrap();
        }
    }

    fs::write(dir.join("a.md"), "hello\n").unwrap();
    let out = sync_once(&cfg, &dev_id(), None, &SyncOptions::default()).unwrap();
    assert!(out.pruned_backups >= 3);

    let repo = git2::Repository::open(&dir).unwrap();
    let remaining = repo
        .references_glob("refs/safefold/backups/*")
        .unwrap()
        .count();
    assert!(remaining <= 2);
}
