use std::fs;
use std::path::Path;
use sync_core::{
    clone_from_remote, init_folder, list_deleted_files, resolve_conflict, restore_file_version,
    sync_once, ConflictResolutionChoice, DeviceIdentity, FolderRecipe, SyncError, SyncOptions,
    SyncedFolderConfig,
};
use tempfile::tempdir;

fn make_identity(device_name: &str, author_name: &str, email: &str) -> DeviceIdentity {
    DeviceIdentity {
        device_id: format!("id-{device_name}"),
        device_name: device_name.to_string(),
        author_name: author_name.to_string(),
        author_email: email.to_string(),
    }
}

fn init_bare_remote(path: &Path) -> String {
    let mut opts = git2::RepositoryInitOptions::new();
    opts.bare(true);
    opts.initial_head("main");
    git2::Repository::init_opts(path, &opts).expect("init bare remote");
    format!("file://{}", path.display())
}

#[test]
fn two_devices_sync_and_auto_merge_non_overlapping_edits() {
    let tmp = tempdir().unwrap();
    let remote_url = init_bare_remote(&tmp.path().join("remote.git"));

    let laptop_id = make_identity("Laptop", "Alex Laptop", "alex@example.com");
    let phone_id = make_identity("Pixel-8", "Alex Phone", "alex@example.com");

    let laptop_dir = tmp.path().join("laptop-notes");
    let mut laptop_cfg = SyncedFolderConfig::new(
        "Notes",
        laptop_dir.clone(),
        Some(remote_url.clone()),
        FolderRecipe::Notes,
    );
    laptop_cfg.auto_lfs = false;

    fs::create_dir_all(&laptop_dir).unwrap();
    fs::write(laptop_dir.join("welcome.md"), "# Welcome\n").unwrap();

    init_folder(&laptop_cfg, &laptop_id).unwrap();
    let first_sync = sync_once(&laptop_cfg, &laptop_id, None, &SyncOptions::default()).unwrap();
    assert!(first_sync.pushed_remote);

    let phone_dir = tmp.path().join("phone-notes");
    let mut phone_cfg = SyncedFolderConfig::new(
        "Notes",
        phone_dir.clone(),
        Some(remote_url),
        FolderRecipe::Notes,
    );
    phone_cfg.auto_lfs = false;
    clone_from_remote(&phone_cfg, &phone_id, phone_cfg.remote_url.as_ref().unwrap(), None).unwrap();
    assert_eq!(
        fs::read_to_string(phone_dir.join("welcome.md")).unwrap(),
        "# Welcome\n"
    );

    // Concurrent non-overlapping edits offline on both devices.
    fs::write(laptop_dir.join("laptop-idea.md"), "Idea from laptop\n").unwrap();
    fs::write(phone_dir.join("phone-idea.md"), "Idea from phone\n").unwrap();

    let phone_out = sync_once(&phone_cfg, &phone_id, None, &SyncOptions::default()).unwrap();
    assert!(phone_out.pushed_remote);

    let laptop_out = sync_once(&laptop_cfg, &laptop_id, None, &SyncOptions::default()).unwrap();
    assert!(laptop_out.merged_cleanly);
    assert!(laptop_out.conflicts_created.is_empty());
    assert!(laptop_out.pushed_remote);

    let phone_catchup = sync_once(&phone_cfg, &phone_id, None, &SyncOptions::default()).unwrap();
    assert!(phone_catchup.fast_forwarded);
    assert!(phone_dir.join("laptop-idea.md").exists());
    assert!(laptop_dir.join("phone-idea.md").exists());
}

#[test]
fn simultaneous_overlapping_edit_creates_keep_both_conflict_copy_without_markers() {
    let tmp = tempdir().unwrap();
    let remote_url = init_bare_remote(&tmp.path().join("remote.git"));

    let laptop_id = make_identity("Laptop", "Laptop", "alex@example.com");
    let phone_id = make_identity("Pixel-8", "Pixel-8", "alex@example.com");

    let laptop_dir = tmp.path().join("laptop-ledger");
    let laptop_cfg = SyncedFolderConfig::new(
        "Finances",
        laptop_dir.clone(),
        Some(remote_url.clone()),
        FolderRecipe::FinanceLedgers,
    );
    fs::create_dir_all(&laptop_dir).unwrap();
    fs::write(laptop_dir.join("2027.ledger"), "2027-01-01 Opening\n  Assets:Cash  $100\n").unwrap();
    init_folder(&laptop_cfg, &laptop_id).unwrap();
    sync_once(&laptop_cfg, &laptop_id, None, &SyncOptions::default()).unwrap();

    let phone_dir = tmp.path().join("phone-ledger");
    let phone_cfg = SyncedFolderConfig::new(
        "Finances",
        phone_dir.clone(),
        Some(remote_url),
        FolderRecipe::FinanceLedgers,
    );
    clone_from_remote(&phone_cfg, &phone_id, phone_cfg.remote_url.as_ref().unwrap(), None).unwrap();

    // Both edit the exact same file offline.
    fs::write(
        phone_dir.join("2027.ledger"),
        "2027-01-01 Coffee\n  Expenses:Food  $5\n",
    )
    .unwrap();
    fs::write(
        laptop_dir.join("2027.ledger"),
        "2027-01-01 Groceries\n  Expenses:Food  $42\n",
    )
    .unwrap();

    sync_once(&phone_cfg, &phone_id, None, &SyncOptions::default()).unwrap();
    let laptop_out = sync_once(&laptop_cfg, &laptop_id, None, &SyncOptions::default()).unwrap();

    assert_eq!(laptop_out.conflicts_created.len(), 1);
    let conflict = &laptop_out.conflicts_created[0];
    assert_eq!(conflict.original_path, "2027.ledger");
    assert!(conflict.conflict_copy_path.contains(" (Copy from Pixel-8 - "));

    let primary_content = fs::read_to_string(laptop_dir.join("2027.ledger")).unwrap();
    let copy_content = fs::read_to_string(laptop_dir.join(&conflict.conflict_copy_path)).unwrap();
    assert!(!primary_content.contains("<<<<<<<"));
    assert!(primary_content.contains("Groceries"));
    assert!(copy_content.contains("Coffee"));

    // User chooses to keep Phone's version via resolver.
    resolve_conflict(
        &laptop_dir,
        &laptop_id,
        &conflict.original_path,
        &conflict.conflict_copy_path,
        ConflictResolutionChoice::KeepTheirs,
    )
    .unwrap();
    assert!(!laptop_dir.join(&conflict.conflict_copy_path).exists());
    assert!(fs::read_to_string(laptop_dir.join("2027.ledger"))
        .unwrap()
        .contains("Coffee"));
}

#[test]
fn time_machine_restores_deleted_file_and_mass_deletion_guard_blocks_wipe() {
    let tmp = tempdir().unwrap();
    let laptop_id = make_identity("Laptop", "Alex", "alex@example.com");
    let dir = tmp.path().join("notes");
    let cfg = SyncedFolderConfig::new("Notes", dir.clone(), None, FolderRecipe::Notes);

    fs::create_dir_all(&dir).unwrap();
    for i in 0..25 {
        fs::write(dir.join(format!("note-{i}.md")), format!("Content {i}\n")).unwrap();
    }
    init_folder(&cfg, &laptop_id).unwrap();

    // Delete 1 file -> allowed and recoverable via Time Machine.
    fs::remove_file(dir.join("note-0.md")).unwrap();
    sync_once(&cfg, &laptop_id, None, &SyncOptions::default()).unwrap();
    assert!(!dir.join("note-0.md").exists());

    let deleted = list_deleted_files(&dir, 10).unwrap();
    let entry = deleted.iter().find(|d| d.path == "note-0.md").unwrap();
    restore_file_version(&dir, &entry.commit_id, &entry.path, &laptop_id).unwrap();
    assert_eq!(fs::read_to_string(dir.join("note-0.md")).unwrap(), "Content 0\n");

    // Delete 20 files at once -> mass-deletion circuit breaker trips!
    for i in 1..=20 {
        fs::remove_file(dir.join(format!("note-{i}.md"))).unwrap();
    }
    let err = sync_once(&cfg, &laptop_id, None, &SyncOptions::default()).unwrap_err();
    assert!(matches!(err, SyncError::MassDeletionBlocked { .. }));
}

#[test]
fn books_recipe_automatically_routes_large_pdf_to_lfs_pointer() {
    let tmp = tempdir().unwrap();
    let laptop_id = make_identity("Laptop", "Alex", "alex@example.com");
    let dir = tmp.path().join("books");
    let cfg = SyncedFolderConfig::new("Books", dir.clone(), None, FolderRecipe::BooksEbooks);

    fs::create_dir_all(&dir).unwrap();
    init_folder(&cfg, &laptop_id).unwrap();

    // 6 MB PDF exceeds BooksEbooks 5 MB auto-LFS threshold.
    let big_pdf = vec![0x25u8; 6 * 1024 * 1024];
    fs::write(dir.join("rust-book.pdf"), &big_pdf).unwrap();

    let out = sync_once(&cfg, &laptop_id, None, &SyncOptions::default()).unwrap();
    assert_eq!(out.lfs_routed_files, vec!["rust-book.pdf"]);

    let pointer_bytes = fs::read(dir.join("rust-book.pdf")).unwrap();
    let ptr = sync_lfs::parse_pointer(&pointer_bytes).expect("stored as LFS pointer");
    assert_eq!(ptr.size as usize, big_pdf.len());
    assert!(sync_lfs::read_local_object(&dir.join(".git"), &ptr.oid)
        .unwrap()
        .is_some());
}
