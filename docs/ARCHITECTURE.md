# Architecture & Technical Design

## 1. Architectural Principles

1. **Single Sync Core (`sync-core`):** All Git operations, conflict handling, safety snapshots, `.gitignore`/LFS rules, dangerous-folder checks, and state transitions live in one Rust library crate. Desktop and Android UIs never duplicate Git logic.
2. **Headless Daemon + Disposable GUI Window:** On Desktop, the tiny Rust daemon + system tray run continuously (`~15–20 MB` RAM), while the Tauri WebView GUI window is **created on demand and destroyed on close** so zero Chromium/WebKit memory sits idle in the background.
3. **Zero Mandatory External Tools:** Embedded `libgit2` (`git2`) + `gitoxide` (`gix`) + pure-Rust HTTPS LFS (`sync-lfs`) mean Android needs zero external `git` binaries, and Desktop users aren't blocked if `git` isn't installed.
4. **Never Lose User Data:** Every sync creates an immutable local safety snapshot (`refs/safefold/backups/<utc-ts>`) before merging, and simultaneous edits always preserve both versions cleanly.

---

## 2. Repository & Crate Structure

```text
git-sync-app/
├── crates/
│   ├── sync-core/          # Sync state machine, conflict copies, guardrails, recipe presets, backup TTL
│   ├── sync-lfs/           # Pure-Rust HTTPS Git LFS batch client + local cache pruner
│   ├── sync-auth/          # GitHub Device Flow, provider REST APIs, multi-device folder discovery, OS keyring
│   ├── sync-daemon/        # OS file watcher, adaptive debouncer, ETag/ls-refs poller, IPC server, notifications
│   ├── sync-cli/           # CLI tool (`safefold`) for diagnostics, headless servers, and automated testing
│   └── sync-ffi/           # UniFFI bridge exposing sync-core + sync-lfs + sync-auth to Kotlin/Android
├── apps/
│   ├── desktop/            # Tauri v2 Desktop GUI (on-demand WebView) + lightweight Rust Tray
│   └── android/            # Kotlin + Jetpack Compose + WorkManager + ForegroundService Android app
├── docs/                   # User flows, architecture, edge cases, platform blueprints
└── tests/                  # Multi-client sync simulation & fault-injection suites
```

---

## 3. High-Level Data & Control Flow

```text
+-------------------------------------------------------------------+
|                         User Applications                         |
|      (Obsidian, hledger, Expense Apps, eBook Readers, Files)      |
+---------------------------------+---------------------------------+
                                  | Plain local files
                                  v
+-------------------------------------------------------------------+
|                        Synced Folder Tree                         |
|   ~/Notes/          ~/Finances/          ~/Books/                 |
+---+-----------------------------+-----------------------------+---+
    | Kernel FS Events            | Working Tree                ^
    v                             v                             |
+-------------------+    +--------------------+                 |
|  Early-Filter     |--->|    sync-daemon     |-----------------+
|  File Watcher &   |    |  - Adaptive Debounce   Atomic Sync,
|  Debouncer        |    |  - ETag/ls-refs Poll   Keep-Both Copies,
+-------------------+    |  - Lock & Retry Mgr    Backup Snapshots
                         |  - Quiet Notifications
                         +----+----------+----+
                              |          ^
           Calls              v          | IPC (Unix Socket / Named Pipe)
                   +--------------+   +--+-------------------+
                   |  sync-core   |   |  Desktop Tray +      |
                   |  + sync-lfs  |   |  On-Demand GUI / CLI |
                   |  + sync-auth |   +----------------------+
                   +------+-------+
                          | HTTPS (OAuth Token + Conditional ETag) or SSH
                          v
             +-------------------------+
             | Remote Git Host         |
             | (GitHub / GitLab / etc) |
             +-------------------------+
```

---

## 4. Performance & Efficiency Architecture

To make background syncing truly invisible on laptops, desktops, and phones:

### 4.1 Network Efficiency (Near-Zero Polling Bandwidth)
Instead of running full `git fetch` cycles every few minutes when nothing has changed:
- **GitHub Remotes:** Query `GET /repos/{owner}/{repo}/git/ref/heads/{branch}` with HTTP `If-None-Match: "<last_etag>"`.
  - Unchanged remote returns **`304 Not Modified`** (~200 bytes, empty body, **does not consume GitHub primary rate-limit quota**!).
- **Generic Git Remotes (GitLab / Gitea / SSH):** Run a lightweight protocol-v2 `ls-refs` tip check over one connection and compare the remote commit OID against local `refs/remotes/origin/<branch>`.
- Only when the remote commit SHA actually changes does `sync-core` initiate packfile fetch/merge!

### 4.2 CPU & Watcher Efficiency
- **Pre-Stat Path Filtering:** Watcher events inside `.git/`, temp patterns (`*.tmp`, `*.swp`, `~$*`), and `.gitignore` rules are discarded immediately in memory *before* calling `stat()` or SHA hashing.
- **Fast Index Stat Cache:** Uses standard Git index metadata (`mtime` + size + inode) so scanning a 5,000-file Notes folder completes in milliseconds without re-hashing unchanged files.
- **Adaptive Debounce & Burst Coalescing:** Waits `5s` after the last edit (bounded by a `30s` max-wait ceiling) so active typing produces clean batched snapshots instead of constant disk/network churn.
- **Idle-Only Maintenance:** Repo repacking/GC runs only when idle (and plugged in on laptops/phones).

### 4.3 Disk & Mobile Storage Efficiency
- **No Unbounded Backup Bloat:** Local safety refs (`refs/safefold/backups/*`) automatically expire on a retention policy (e.g., retain last 20 snapshots or 14 days *only for changes already safely synced to remote*).
- **LFS Auto-Pruning (`sync-lfs prune`):** Once large files (PDFs, EPUBs) are confirmed uploaded and no longer needed as old local history caches, stale `.git/lfs/objects` older than a grace period (e.g. 7 days) are pruned automatically to prevent 2x–3x disk bloat.
- **Space-Saver Mode (Default on Android, Optional on Desktop):**
  - Shallow clone (`depth=1`) downloads only the latest version of files—saving 80–95% initial download time and storage. Full older commit history is fetched lazily on demand only if the user opens *Past Versions*.
  - **On-Demand Large Files (Books & eBooks):** Downloads lightweight placeholder entries so users see their entire library list, fetching actual PDF/EPUB bytes only when tapped or pinned offline.

### 4.4 Memory & Battery Efficiency
- **Desktop:** `sync-daemon` + native tray targets **< 20 MB RAM** and **~0% idle CPU**. The Tauri WebView opens on demand and is **destroyed (not merely hidden)** when the user closes the dashboard window.
- **Power & Network Awareness:** Widens polling intervals when on battery saver; pauses large uploads/downloads on metered connections (default *Wi-Fi Only* for large transfers on Android).

---

## 5. Invisible System Git Preflight & Zero-Setup Onboarding

### 5.1 Silent Environment Detection (`PreflightReport`)
1. Checks if `~/.gitconfig` / XDG git config already exists:
   - **If present:** Reads `user.name` and `user.email` cleanly and respects developer setups (never overwrites global `.gitconfig`, and sets `commit.gpgsign = false` inside SafeFold-managed local repos so pinentry/YubiKey prompts never freeze the background daemon!).
   - **If absent (typical noob):** Does NOT block or ask technical questions! Automatically uses the user's GitHub profile display name + GitHub `noreply` email (or an app-generated fallback) for snapshots, and optionally writes standard `~/.gitconfig` identity so standard CLI tools also work if installed later.
2. Checks if `git` binary exists on `PATH` (optional diagnostic only—sync works regardless).

### 5.2 GitHub Authentication & Multi-Device Discovery
- **Auth Flow:** **GitHub App (User-to-Server Device Flow)** evaluated first (narrower permissions and short-lived refreshable tokens vs broad OAuth App scopes), with standard OAuth Device Flow fallback if needed.
- **Token Storage:** Stored strictly in OS Keyring (`Secret Service` on Linux, `Credential Manager` on Windows, `Keystore` on Android)—never written to plaintext config files.
- **2nd-Device Auto-Discovery:** Every SafeFold-created private repo gets tagged (e.g., `safefold-managed` topic or lightweight `.safefold-meta.json` manifest) so signing in on a second PC or phone immediately displays all synced folders in a 1-click checklist!

---

## 6. Per-Repo Sync State Machine & Atomic Conflict Safety

Each folder runs an independent serialized async queue so watcher triggers, periodic checks, and manual "Sync Now" clicks never race on `.git/index`:

```text
  [Idle / Synced]
        |
        +---(Debounced edit / Remote tip changed / Manual Sync)---> [Preflight & Guardrails]
                                                                          |
          1. Clean stale .git/index.lock if process dead                  |
          2. Check mass-deletion & dangerous-path circuit breakers        |
          3. Check filename portability & case collisions                 |
          4. Auto-route large files per folder recipe / size caps         |
          5. Create safety snapshot ref (refs/safefold/backups/<ts>)       |
        v                                                                 |
  [Snapshot Local Changes] ---> (Nothing local?) ---> [Check Remote Tip]  |
        |                                                    |            |
        v                                                    |            |
  [Check Remote Tip (ETag / ls-refs)] <----------------------+            |
        |                                                                 |
        +---(Remote tip == local remote ref)                              |
        |       +---(Local ahead)---> [Upload / Push] ---> [Idle]         |
        |       +---(In sync)----------------------------> [Idle]         |
        |                                                                 |
        +---(Remote tip changed)---> [Fetch Delta]                        |
                |                                                         |
                +---(Local unchanged)---> [Fast-Forward] ---> [Idle]      |
                |                                                         |
                +---(Both changed)------> [In-Memory 3-Way Merge]         |
                                                |                         |
                                  +-------------+-------------+           |
                                  | (Clean)                   | (Overlap) |
                                  v                           v           |
                           [Auto-Merge]           [Keep Local File +      |
                           & Upload               Save Incoming Copy +    |
                                                  Notify Conflict]        |
                                  |                           |           |
                                  +-------------+-------------+           |
                                                v                         |
                                         [Upload & Idle]                  |
```

### Why Single-Step 3-Way Merge + Keep-Both Copies?
- Multi-commit `rebase` can stall in fragile intermediate states on mobile or interrupted networks.
- In-memory `git2` 3-way merge resolves cleanly in **one atomic commit**, and when lines/binaries overlap, writing a deterministic conflict copy (`name (Copy from <Device> - <Time>).ext`) preserves **100% of both edits** while keeping the open file on disk valid for Obsidian/ledger/PDF apps.

---

## 7. Daemon IPC & Local State

- **Transport:** Unix Domain Socket (`$XDG_RUNTIME_DIR/safefold/daemon.sock` on Linux, mode `0600`) / Named Pipe (`\\.\pipe\safefold-<sid>` on Windows).
- **Protocol:** JSON-RPC 2.0 request/response + reactive server-pushed event stream (`StatusChanged`, `SyncProgress`, `ConflictCreated`, `ActionRequired`), so the Tray and GUI stay live with zero polling.
- **Persistence:**
  - `config.toml`: Registered folders, recipes, user preferences.
  - `state.db` (SQLite): Recent sync history, unresolved simultaneous-edit records, pending large-file prompts, cached remote ETags, and exponential backoff timers.
