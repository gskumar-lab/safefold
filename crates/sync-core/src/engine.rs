use crate::config::{ConflictMode, DeviceIdentity, FolderRecipe, SyncedFolderConfig};
use crate::conflict::{
    format_conflict_filename, is_conflict_copy_name, ConflictCopyInfo, ConflictResolutionChoice,
};
use crate::error::SyncError;
use crate::guardrails::{
    check_filename_portability, check_mass_deletion, clean_stale_locks, find_case_collisions,
};
use chrono::{DateTime, Duration as ChronoDuration, Utc};
use git2::{
    build::CheckoutBuilder, Cred, CredentialType, FetchOptions, IndexAddOption, Oid, PushOptions,
    RemoteCallbacks, Repository, RepositoryInitOptions, Signature, StatusOptions,
};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime};
use sync_auth::StoredCredential;
use sync_lfs::{parse_pointer, store_local_object, LfsPointer};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncOutcome {
    pub local_committed: bool,
    pub committed_files: usize,
    pub fetched_remote: bool,
    pub pushed_remote: bool,
    pub fast_forwarded: bool,
    pub merged_cleanly: bool,
    pub conflicts_created: Vec<ConflictCopyInfo>,
    pub lfs_routed_files: Vec<String>,
    pub cleaned_stale_locks: usize,
    pub pruned_backups: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub id: String,
    pub timestamp_utc: DateTime<Utc>,
    pub author_name: String,
    pub summary: String,
    pub changed_files: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeletedFileEntry {
    pub path: String,
    pub commit_id: String,
    pub deleted_at_utc: DateTime<Utc>,
}

#[derive(Debug, Clone, Default)]
pub struct SyncOptions {
    pub allow_mass_deletion: bool,
    pub force_large_files: bool,
}

/// Initializes a directory for SafeFold with cross-platform defaults, recipe rules,
/// and an initial snapshot commit.
pub fn init_folder(
    cfg: &SyncedFolderConfig,
    identity: &DeviceIdentity,
) -> Result<(), SyncError> {
    if identity.author_name.trim().is_empty() || identity.author_email.trim().is_empty() {
        return Err(SyncError::MissingIdentity);
    }

    fs::create_dir_all(&cfg.local_path)?;

    let mut init_opts = RepositoryInitOptions::new();
    init_opts.initial_head(&cfg.branch);
    let repo = Repository::init_opts(&cfg.local_path, &init_opts)?;

    configure_managed_repo(&repo)?;
    write_recipe_files(&cfg.local_path, cfg.recipe)?;

    if let Some(url) = &cfg.remote_url {
        if repo.find_remote("origin").is_err() {
            repo.remote("origin", url)?;
        }
    }

    let sig = Signature::now(&identity.author_name, &identity.author_email)?;
    let mut index = repo.index()?;
    index.add_all(["."].iter(), IndexAddOption::DEFAULT, None)?;
    index.write()?;
    let tree_id = index.write_tree()?;
    let tree = repo.find_tree(tree_id)?;

    if repo.head().is_err() {
        repo.commit(
            Some("HEAD"),
            &sig,
            &sig,
            &format!("Initial backup ({})", identity.device_name),
            &tree,
            &[],
        )?;
    }

    Ok(())
}

/// Clones an existing remote folder (optionally shallow `depth=1` for Space-Saver mode).
pub fn clone_from_remote(
    cfg: &SyncedFolderConfig,
    identity: &DeviceIdentity,
    remote_url: &str,
    cred: Option<&StoredCredential>,
) -> Result<(), SyncError> {
    let mut builder = git2::build::RepoBuilder::new();
    let mut fetch_opts = build_fetch_options(cred);
    if let Some(depth) = cfg.space_saver_depth {
        fetch_opts.depth(depth as i32);
    }
    builder.fetch_options(fetch_opts);
    builder.branch(&cfg.branch);

    let repo = builder.clone(remote_url, &cfg.local_path)?;
    configure_managed_repo(&repo)?;
    let _ = identity;
    Ok(())
}

/// Runs one serialized sync cycle: self-heals stale locks, validates guardrails,
/// snapshots local edits, checks/fetches remote, merges safely, and pushes.
pub fn sync_once(
    cfg: &SyncedFolderConfig,
    identity: &DeviceIdentity,
    cred: Option<&StoredCredential>,
    options: &SyncOptions,
) -> Result<SyncOutcome, SyncError> {
    if !cfg.local_path.exists() || !cfg.local_path.join(".git").exists() {
        return Err(SyncError::FolderMissing(cfg.local_path.clone()));
    }
    if identity.author_name.trim().is_empty() || identity.author_email.trim().is_empty() {
        return Err(SyncError::MissingIdentity);
    }

    let repo = Repository::open(&cfg.local_path)?;
    configure_managed_repo(&repo)?;

    let cleaned_locks = clean_stale_locks(
        repo.path(),
        Duration::from_secs(120),
        SystemTime::now(),
    )?;

    let mut outcome = SyncOutcome {
        local_committed: false,
        committed_files: 0,
        fetched_remote: false,
        pushed_remote: false,
        fast_forwarded: false,
        merged_cleanly: false,
        conflicts_created: Vec::new(),
        lfs_routed_files: Vec::new(),
        cleaned_stale_locks: cleaned_locks.len(),
        pruned_backups: 0,
    };

    // Guardrail scan on working tree changes before staging.
    let audit = audit_working_tree(&repo, cfg, options)?;
    if cfg.auto_lfs {
        for rel_path in &audit.lfs_candidates {
            route_file_to_lfs(&repo, &cfg.local_path, rel_path)?;
            outcome.lfs_routed_files.push(rel_path.clone());
        }
    }

    // Stage and commit local changes if any.
    if audit.has_changes {
        create_backup_snapshot(&repo, Utc::now())?;
        let committed_count = stage_and_commit(&repo, identity, audit.changed_summary)?;
        if committed_count > 0 {
            outcome.local_committed = true;
            outcome.committed_files = committed_count;
        }
    }

    // Remote sync (if remote configured).
    if cfg.remote_url.is_some() && repo.find_remote("origin").is_ok() {
        sync_with_remote(
            &repo,
            cfg,
            identity,
            cred,
            &mut outcome,
        )?;
        outcome.pruned_backups = prune_old_backups(
            &repo,
            cfg.backup_retention_count,
            cfg.backup_retention_days,
            Utc::now(),
        )?;
    }

    Ok(outcome)
}

/// Resolves a simultaneous edit conflict copy according to the user's choice.
pub fn resolve_conflict(
    folder_path: &Path,
    identity: &DeviceIdentity,
    original_rel_path: &str,
    conflict_copy_rel_path: &str,
    choice: ConflictResolutionChoice,
) -> Result<(), SyncError> {
    let repo = Repository::open(folder_path)?;
    let orig_abs = folder_path.join(original_rel_path);
    let copy_abs = folder_path.join(conflict_copy_rel_path);

    match choice {
        ConflictResolutionChoice::KeepMine => {
            if copy_abs.exists() {
                fs::remove_file(&copy_abs)?;
            }
        }
        ConflictResolutionChoice::KeepTheirs => {
            if copy_abs.exists() {
                fs::copy(&copy_abs, &orig_abs)?;
                fs::remove_file(&copy_abs)?;
            }
        }
        ConflictResolutionChoice::KeepBoth => {
            // Both files stay on disk; no filesystem mutation needed.
            return Ok(());
        }
    }

    let sig = Signature::now(&identity.author_name, &identity.author_email)?;
    let mut index = repo.index()?;
    index.add_all(["."].iter(), IndexAddOption::DEFAULT, None)?;
    index.update_all(["."].iter(), None)?;
    index.write()?;

    let tree_id = index.write_tree()?;
    let tree = repo.find_tree(tree_id)?;
    let head_commit = repo.head()?.peel_to_commit()?;
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        &format!("Resolved simultaneous edit in {original_rel_path} ({})", identity.device_name),
        &tree,
        &[&head_commit],
    )?;

    Ok(())
}

/// Lists recent saved snapshots for the Time Machine UI.
pub fn list_history(folder_path: &Path, limit: usize) -> Result<Vec<HistoryEntry>, SyncError> {
    let repo = Repository::open(folder_path)?;
    let mut revwalk = repo.revwalk()?;
    revwalk.push_head()?;
    revwalk.set_sorting(git2::Sort::TIME)?;

    let mut entries = Vec::new();
    for oid_res in revwalk.take(limit) {
        let oid = oid_res?;
        let commit = repo.find_commit(oid)?;
        let ts = DateTime::from_timestamp(commit.time().seconds(), 0).unwrap_or_else(Utc::now);
        let changed_files = collect_commit_changed_files(&repo, &commit)?;
        entries.push(HistoryEntry {
            id: oid.to_string(),
            timestamp_utc: ts,
            author_name: commit.author().name().unwrap_or("Unknown").to_string(),
            summary: commit.summary().unwrap_or("Saved snapshot").to_string(),
            changed_files,
        });
    }
    Ok(entries)
}

/// Lists files that were deleted in recent history so users can restore them easily.
pub fn list_deleted_files(
    folder_path: &Path,
    limit: usize,
) -> Result<Vec<DeletedFileEntry>, SyncError> {
    let repo = Repository::open(folder_path)?;
    let mut revwalk = repo.revwalk()?;
    revwalk.push_head()?;
    revwalk.set_sorting(git2::Sort::TIME)?;

    let mut deleted = Vec::new();
    for oid_res in revwalk.take(limit) {
        let oid = oid_res?;
        let commit = repo.find_commit(oid)?;
        if commit.parent_count() == 0 {
            continue;
        }
        let parent_commit = commit.parent(0)?;
        let parent_tree = parent_commit.tree()?;
        let curr_tree = commit.tree()?;
        let diff = repo.diff_tree_to_tree(Some(&parent_tree), Some(&curr_tree), None)?;
        let ts = DateTime::from_timestamp(commit.time().seconds(), 0).unwrap_or_else(Utc::now);
        for delta in diff.deltas() {
            if delta.status() == git2::Delta::Deleted {
                if let Some(p) = delta.old_file().path().and_then(|p| p.to_str()) {
                    deleted.push(DeletedFileEntry {
                        path: p.to_string(),
                        // Point to the parent snapshot where the file still existed.
                        commit_id: parent_commit.id().to_string(),
                        deleted_at_utc: ts,
                    });
                }
            }
        }
    }
    Ok(deleted)
}

/// Scans small text files in `root` for Git LFS pointer files so `sync-daemon`
/// can transfer corresponding blobs via `LfsHttpClient`.
pub fn collect_lfs_pointers_in_dir(root: &Path) -> Vec<LfsPointer> {
    let mut pointers = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.file_name().and_then(|n| n.to_str()) == Some(".git") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                stack.push(path);
            } else if meta.is_file() && meta.len() <= 1024 {
                if let Ok(bytes) = fs::read(&path) {
                    if let Some(ptr) = parse_pointer(&bytes) {
                        pointers.push(ptr);
                    }
                }
            }
        }
    }
    pointers
}

/// Restores a file from a past snapshot commit into the working directory and snapshots it.
pub fn restore_file_version(
    folder_path: &Path,
    commit_id: &str,
    rel_path: &str,
    identity: &DeviceIdentity,
) -> Result<(), SyncError> {
    let repo = Repository::open(folder_path)?;
    let oid = Oid::from_str(commit_id)?;
    let commit = repo.find_commit(oid)?;
    let tree = commit.tree()?;
    let entry = tree.get_path(Path::new(rel_path))?;
    let blob = repo.find_blob(entry.id())?;

    let dest = folder_path.join(rel_path);
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(&dest, blob.content())?;

    let sig = Signature::now(&identity.author_name, &identity.author_email)?;
    let mut index = repo.index()?;
    index.add_path(Path::new(rel_path))?;
    index.write()?;
    let new_tree_id = index.write_tree()?;
    let new_tree = repo.find_tree(new_tree_id)?;
    let head_commit = repo.head()?.peel_to_commit()?;
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        &format!("Restored {rel_path} ({})", identity.device_name),
        &new_tree,
        &[&head_commit],
    )?;

    Ok(())
}

fn configure_managed_repo(repo: &Repository) -> Result<(), SyncError> {
    let mut cfg = repo.config()?;
    cfg.set_bool("core.filemode", false)?;
    cfg.set_bool("core.autocrlf", false)?;
    cfg.set_bool("core.longpaths", true)?;
    cfg.set_bool("commit.gpgsign", false)?;
    cfg.set_bool("safefold.managed", true)?;
    Ok(())
}

fn write_recipe_files(root: &Path, recipe: FolderRecipe) -> Result<(), SyncError> {
    let gitignore_path = root.join(".gitignore");
    if !gitignore_path.exists() {
        fs::write(&gitignore_path, recipe.gitignore_contents())?;
    }
    let attrs_path = root.join(".gitattributes");
    if !attrs_path.exists() {
        fs::write(&attrs_path, recipe.gitattributes_contents())?;
    }
    Ok(())
}

struct WorkingTreeAudit {
    has_changes: bool,
    changed_summary: usize,
    lfs_candidates: Vec<String>,
}

fn audit_working_tree(
    repo: &Repository,
    cfg: &SyncedFolderConfig,
    options: &SyncOptions,
) -> Result<WorkingTreeAudit, SyncError> {
    let mut status_opts = StatusOptions::new();
    status_opts
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .renames_head_to_index(true);
    let statuses = repo.statuses(Some(&mut status_opts))?;

    let mut tracked_paths = Vec::new();
    let head_index = repo.index()?;
    for entry in head_index.iter() {
        if let Ok(p) = std::str::from_utf8(&entry.path) {
            tracked_paths.push(p.to_string());
        }
    }

    let mut deleted_count = 0usize;
    let mut all_active_paths = tracked_paths.clone();
    let mut lfs_candidates = Vec::new();
    let mut changed_summary = 0usize;

    let hard_cap = cfg.recipe.hard_raw_git_limit_bytes();
    let lfs_threshold = cfg.recipe.auto_lfs_threshold_bytes();

    for entry in statuses.iter() {
        let st = entry.status();
        let Some(rel_path) = entry.path() else {
            continue;
        };
        changed_summary += 1;

        if st.is_wt_deleted() || st.is_index_deleted() {
            deleted_count += 1;
            continue;
        }

        if let Some(reason) = check_filename_portability(rel_path) {
            return Err(SyncError::InvalidPortableFilename {
                path: rel_path.to_string(),
                reason,
            });
        }

        if st.is_wt_new() && !all_active_paths.iter().any(|p| p == rel_path) {
            all_active_paths.push(rel_path.to_string());
        }

        let abs_path = cfg.local_path.join(rel_path);
        if abs_path.is_file() {
            let meta = fs::metadata(&abs_path)?;
            let size = meta.len();
            if size > hard_cap && !cfg.auto_lfs && !options.force_large_files {
                return Err(SyncError::OversizedFile {
                    path: rel_path.to_string(),
                    size_bytes: size,
                    limit_bytes: hard_cap,
                });
            }
            if cfg.auto_lfs && size >= lfs_threshold {
                let head_bytes = fs::read(&abs_path)?;
                if !sync_lfs::is_lfs_pointer(&head_bytes) {
                    lfs_candidates.push(rel_path.to_string());
                }
            }
        }
    }

    if !options.allow_mass_deletion {
        check_mass_deletion(tracked_paths.len(), deleted_count, cfg.recipe)?;
    }

    let collisions = find_case_collisions(&all_active_paths);
    if let Some((existing, incoming)) = collisions.into_iter().next() {
        return Err(SyncError::CaseCollision { existing, incoming });
    }

    Ok(WorkingTreeAudit {
        has_changes: changed_summary > 0,
        changed_summary,
        lfs_candidates,
    })
}

fn route_file_to_lfs(repo: &Repository, root: &Path, rel_path: &str) -> Result<(), SyncError> {
    let abs = root.join(rel_path);
    let data = fs::read(&abs)?;
    if sync_lfs::is_lfs_pointer(&data) {
        return Ok(());
    }
    let ptr = store_local_object(repo.path(), &data)?;
    fs::write(&abs, ptr.to_pointer_bytes())?;
    Ok(())
}

fn stage_and_commit(
    repo: &Repository,
    identity: &DeviceIdentity,
    changed_hint: usize,
) -> Result<usize, SyncError> {
    let mut index = repo.index()?;
    index.add_all(["."].iter(), IndexAddOption::DEFAULT, None)?;
    index.update_all(["."].iter(), None)?;
    index.write()?;

    let tree_id = index.write_tree()?;
    let tree = repo.find_tree(tree_id)?;
    let sig = Signature::now(&identity.author_name, &identity.author_email)?;

    if let Ok(head) = repo.head() {
        let parent = head.peel_to_commit()?;
        if parent.tree_id() == tree_id {
            return Ok(0);
        }
        let msg = if changed_hint == 1 {
            format!("Updated 1 file ({})", identity.device_name)
        } else {
            format!("Updated {changed_hint} files ({})", identity.device_name)
        };
        repo.commit(Some("HEAD"), &sig, &sig, &msg, &tree, &[&parent])?;
    } else {
        repo.commit(
            Some("HEAD"),
            &sig,
            &sig,
            &format!("Saved snapshot ({})", identity.device_name),
            &tree,
            &[],
        )?;
    }

    Ok(changed_hint)
}

fn create_backup_snapshot(repo: &Repository, now: DateTime<Utc>) -> Result<(), SyncError> {
    let Ok(head) = repo.head() else {
        return Ok(());
    };
    let Some(oid) = head.target() else {
        return Ok(());
    };
    let ref_name = format!("refs/safefold/backups/{}", now.format("%Y%m%dT%H%M%SZ"));
    repo.reference(&ref_name, oid, true, "safefold pre-sync safety snapshot")?;
    Ok(())
}

fn prune_old_backups(
    repo: &Repository,
    keep_count: usize,
    max_age_days: u64,
    now: DateTime<Utc>,
) -> Result<usize, SyncError> {
    let mut refs: Vec<(String, git2::Reference<'_>)> = Vec::new();
    for reference in repo.references_glob("refs/safefold/backups/*")? {
        let r = reference?;
        if let Some(name) = r.name().map(str::to_string) {
            refs.push((name, r));
        }
    }
    refs.sort_by(|a, b| b.0.cmp(&a.0));

    let cutoff = now - ChronoDuration::days(max_age_days as i64);
    let mut removed = 0usize;

    for (idx, (name, mut reference)) in refs.into_iter().enumerate() {
        let ts_part = name.rsplit('/').next().unwrap_or("");
        let expired_by_age = chrono::NaiveDateTime::parse_from_str(ts_part, "%Y%m%dT%H%M%SZ")
            .ok()
            .map(|ndt| ndt.and_utc() < cutoff)
            .unwrap_or(false);

        if idx >= keep_count || expired_by_age {
            reference.delete()?;
            removed += 1;
        }
    }

    Ok(removed)
}

fn sync_with_remote(
    repo: &Repository,
    cfg: &SyncedFolderConfig,
    identity: &DeviceIdentity,
    cred: Option<&StoredCredential>,
    outcome: &mut SyncOutcome,
) -> Result<(), SyncError> {
    let mut remote = repo.find_remote("origin")?;
    let mut fetch_opts = build_fetch_options(cred);
    let refspec = format!("refs/heads/{0}:refs/remotes/origin/{0}", cfg.branch);
    remote.fetch(&[&refspec], Some(&mut fetch_opts), None)?;
    outcome.fetched_remote = true;

    let remote_ref_name = format!("refs/remotes/origin/{}", cfg.branch);
    let Ok(remote_ref) = repo.find_reference(&remote_ref_name) else {
        // Remote branch doesn't exist yet; push our initial branch.
        push_branch(&mut remote, &cfg.branch, cred)?;
        outcome.pushed_remote = true;
        return Ok(());
    };

    let remote_oid = remote_ref.target().ok_or_else(|| {
        SyncError::Config(format!("missing target OID for {remote_ref_name}"))
    })?;
    let local_oid = repo.head()?.target().ok_or_else(|| {
        SyncError::Config("missing HEAD target OID".to_string())
    })?;

    if local_oid == remote_oid {
        return Ok(());
    }

    let (ahead, behind) = repo.graph_ahead_behind(local_oid, remote_oid)?;
    if ahead > 0 && behind == 0 {
        push_branch(&mut remote, &cfg.branch, cred)?;
        outcome.pushed_remote = true;
    } else if ahead == 0 && behind > 0 {
        let remote_obj = repo.find_object(remote_oid, None)?;
        repo.checkout_tree(&remote_obj, Some(CheckoutBuilder::new().force()))?;
        let mut head_ref = repo.head()?;
        head_ref.set_target(remote_oid, "safefold fast-forward")?;
        outcome.fast_forwarded = true;
    } else if ahead > 0 && behind > 0 {
        merge_diverged_branches(repo, cfg, identity, local_oid, remote_oid, outcome)?;
        push_branch(&mut remote, &cfg.branch, cred)?;
        outcome.pushed_remote = true;
    }

    Ok(())
}

fn merge_diverged_branches(
    repo: &Repository,
    cfg: &SyncedFolderConfig,
    identity: &DeviceIdentity,
    local_oid: Oid,
    remote_oid: Oid,
    outcome: &mut SyncOutcome,
) -> Result<(), SyncError> {
    let local_commit = repo.find_commit(local_oid)?;
    let remote_commit = repo.find_commit(remote_oid)?;
    let mut merge_idx = repo.merge_commits(&local_commit, &remote_commit, None)?;

    if !merge_idx.has_conflicts() {
        let tree_id = merge_idx.write_tree_to(repo)?;
        let tree = repo.find_tree(tree_id)?;
        repo.checkout_tree(tree.as_object(), Some(CheckoutBuilder::new().force()))?;
        let sig = Signature::now(&identity.author_name, &identity.author_email)?;
        repo.commit(
            Some("HEAD"),
            &sig,
            &sig,
            &format!("Auto-merged updates ({})", identity.device_name),
            &tree,
            &[&local_commit, &remote_commit],
        )?;
        outcome.merged_cleanly = true;
        return Ok(());
    }

    if cfg.conflict_mode == ConflictMode::DeveloperMarkers {
        return Err(SyncError::Config(
            "manual conflict markers requested".to_string(),
        ));
    }

    // Keep-Both Conflict Copy resolution: preserve local file at primary path and
    // write incoming remote copy beside it with a friendly device+timestamp suffix.
    let remote_device_hint = remote_commit
        .author()
        .name()
        .unwrap_or("OtherDevice")
        .to_string();
    let now = Utc::now();

    let mut conflict_entries = Vec::new();
    {
        let conflicts = merge_idx.conflicts()?;
        for c in conflicts {
            conflict_entries.push(c?);
        }
    }

    let mut resolved_paths: HashSet<String> = HashSet::new();
    let mut repo_index = repo.index()?;

    // Ensure working tree starts from clean merge base of non-conflicting files first:
    // apply clean entries from merge_idx onto working tree where not conflicted.
    for entry in merge_idx.iter() {
        if let Ok(path_str) = std::str::from_utf8(&entry.path) {
            let is_conflicted = conflict_entries.iter().any(|c| {
                c.our
                    .as_ref()
                    .or(c.their.as_ref())
                    .or(c.ancestor.as_ref())
                    .and_then(|e| std::str::from_utf8(&e.path).ok())
                    == Some(path_str)
            });
            if !is_conflicted && !resolved_paths.contains(path_str) {
                if let Ok(blob) = repo.find_blob(entry.id) {
                    let abs = cfg.local_path.join(path_str);
                    if let Some(parent) = abs.parent() {
                        fs::create_dir_all(parent)?;
                    }
                    fs::write(&abs, blob.content())?;
                    repo_index.add_path(Path::new(path_str))?;
                    resolved_paths.insert(path_str.to_string());
                }
            }
        }
    }

    for conflict in conflict_entries {
        let rel_path = conflict
            .our
            .as_ref()
            .or(conflict.their.as_ref())
            .or(conflict.ancestor.as_ref())
            .and_then(|e| std::str::from_utf8(&e.path).ok())
            .ok_or_else(|| SyncError::Config("invalid UTF-8 conflict path".to_string()))?
            .to_string();

        match (conflict.our, conflict.their) {
            (Some(our_entry), Some(their_entry)) => {
                let our_blob = repo.find_blob(our_entry.id)?;
                let their_blob = repo.find_blob(their_entry.id)?;
                let is_binary = our_blob.is_binary() || their_blob.is_binary();

                let primary_abs = cfg.local_path.join(&rel_path);
                if let Some(parent) = primary_abs.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&primary_abs, our_blob.content())?;
                repo_index.add_path(Path::new(&rel_path))?;

                if !is_conflict_copy_name(&rel_path) {
                    let copy_rel = format_conflict_filename(&rel_path, &remote_device_hint, now);
                    let copy_abs = cfg.local_path.join(&copy_rel);
                    fs::write(&copy_abs, their_blob.content())?;
                    repo_index.add_path(Path::new(&copy_rel))?;

                    outcome.conflicts_created.push(ConflictCopyInfo {
                        original_path: rel_path,
                        conflict_copy_path: copy_rel,
                        source_device: remote_device_hint.clone(),
                        created_at_utc: now,
                        is_binary,
                    });
                }
            }
            (Some(our_entry), None) => {
                let our_blob = repo.find_blob(our_entry.id)?;
                let primary_abs = cfg.local_path.join(&rel_path);
                fs::write(&primary_abs, our_blob.content())?;
                repo_index.add_path(Path::new(&rel_path))?;
            }
            (None, Some(their_entry)) => {
                let their_blob = repo.find_blob(their_entry.id)?;
                let primary_abs = cfg.local_path.join(&rel_path);
                if let Some(parent) = primary_abs.parent() {
                    fs::create_dir_all(parent)?;
                }
                fs::write(&primary_abs, their_blob.content())?;
                repo_index.add_path(Path::new(&rel_path))?;
            }
            (None, None) => {}
        }
    }

    repo_index.write()?;
    let tree_id = repo_index.write_tree()?;
    let tree = repo.find_tree(tree_id)?;
    let sig = Signature::now(&identity.author_name, &identity.author_email)?;
    repo.commit(
        Some("HEAD"),
        &sig,
        &sig,
        &format!(
            "Kept both versions after simultaneous edit ({})",
            identity.device_name
        ),
        &tree,
        &[&local_commit, &remote_commit],
    )?;

    Ok(())
}

fn build_fetch_options<'a>(cred: Option<&'a StoredCredential>) -> FetchOptions<'a> {
    let mut callbacks = RemoteCallbacks::new();
    callbacks.credentials(move |_url, _username, allowed| {
        if allowed.contains(CredentialType::USER_PASS_PLAINTEXT) {
            if let Some(c) = cred {
                return Cred::userpass_plaintext(&c.username, &c.access_token);
            }
        }
        Err(git2::Error::from_str(
            "non-interactive authentication required",
        ))
    });
    let mut opts = FetchOptions::new();
    opts.remote_callbacks(callbacks);
    opts
}

fn push_branch(
    remote: &mut git2::Remote<'_>,
    branch: &str,
    cred: Option<&StoredCredential>,
) -> Result<(), SyncError> {
    let mut callbacks = RemoteCallbacks::new();
    callbacks.credentials(move |_url, _username, allowed| {
        if allowed.contains(CredentialType::USER_PASS_PLAINTEXT) {
            if let Some(c) = cred {
                return Cred::userpass_plaintext(&c.username, &c.access_token);
            }
        }
        Err(git2::Error::from_str(
            "non-interactive authentication required",
        ))
    });
    let mut opts = PushOptions::new();
    opts.remote_callbacks(callbacks);
    let refspec = format!("refs/heads/{branch}:refs/heads/{branch}");
    remote.push(&[&refspec], Some(&mut opts))?;
    Ok(())
}

fn collect_commit_changed_files(
    repo: &Repository,
    commit: &git2::Commit<'_>,
) -> Result<Vec<String>, SyncError> {
    let curr_tree = commit.tree()?;
    let parent_tree = if commit.parent_count() > 0 {
        Some(commit.parent(0)?.tree()?)
    } else {
        None
    };
    let diff = repo.diff_tree_to_tree(parent_tree.as_ref(), Some(&curr_tree), None)?;
    let mut paths = Vec::new();
    for delta in diff.deltas() {
        if let Some(p) = delta
            .new_file()
            .path()
            .or_else(|| delta.old_file().path())
            .and_then(|p| p.to_str())
        {
            paths.push(p.to_string());
        }
    }
    Ok(paths)
}
