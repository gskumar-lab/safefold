# Product & Engineering Roadmap

This roadmap sequences development platform-by-platform (**Linux -> Windows -> Android**) while locking in **noob-first UX** and **resource efficiency** from Phase 0.

---

## Phase 0: Workspace, Spec & High-Efficiency Sync Core
**Goal:** Build the shared Rust sync engine (`sync-core`), safety/conflict primitives, and simulation test harness so every later UI/platform inherits rock-solid correctness and speed.

### Deliverables
- **Rust Workspace:**
  - `crates/sync-core` — Git engine, state machine, adaptive debounce coalescer, keep-both conflict resolver, dangerous-folder & size guardrails, `.gitignore`/`.gitattributes` recipe generator, backup ref manager with TTL pruning.
  - `crates/sync-lfs` — Pure-Rust HTTPS Git LFS batch client + local LFS cache pruner (works identically on Desktop and Android with zero `git-lfs` binary dependency).
  - `crates/sync-auth` — GitHub Device Flow OAuth / App client, private repo creation + multi-device folder discovery, OS keyring abstraction.
  - `crates/sync-daemon` — Event-driven background watcher, conditional remote polling (`ETag` / `ls-refs`), IPC server, anti-spam notification dispatcher.
  - `crates/sync-cli` — Developer & headless CLI (`safefold status`, `add`, `sync`, `doctor`, `history`).
- **Deterministic Simulation Test Suite (`tests/`):**
  - Multi-client bare-remote simulation covering offline edits, non-overlapping merges, simultaneous text & binary conflicts, stale `index.lock` recovery, large-file interception, and mass-deletion circuit breakers.

### Exit Criteria
- `sync-core` passes 100% of sync/conflict/recovery simulations with zero data loss, zero raw conflict markers, and verified pre-sync safety snapshots.

---

## Phase 1: Linux Headless Daemon, Invisible Setup & Fast Sync Loop
**Goal:** Deliver an ultra-lightweight Linux background daemon with automatic Git preflight, 1-click GitHub setup, and efficient remote polling.

### Deliverables
- **Invisible System Preflight (`PreflightReport`):**
  - Works seamlessly even if `git` CLI is missing on the system (uses embedded `libgit2`/`gix`).
  - If `~/.gitconfig` exists, reads identity gently without modifying developer settings; if absent, derives identity automatically from GitHub sign-in (and optionally writes clean config for CLI interoperability).
- **1-Click GitHub Device Flow + Multi-Folder Discovery:**
  - Browser device login (`github.com/login/device`), clipboard auto-copy, OS Secret Service (`libsecret` / KWallet) storage.
  - Auto-creates private repos tagged for SafeFold discovery so 2nd/3rd devices see all synced folders in one list.
- **High-Efficiency `sync-daemon`:**
  - Kernel `inotify` watcher with early path filtering (skips `.git/` and ignored patterns before stat/hash) + adaptive debounce (`5s` quiet window, `30s` max-wait).
  - **Lightweight Remote Polling:** Uses GitHub conditional ETag (`304 Not Modified` — ~200 bytes, zero rate-limit burn) or Git protocol-v2 `ls-refs` before triggering pack downloads.
  - Auto-cleanup of stale `.git/index.lock` and periodic retention pruning of old backup refs.
  - D-Bus desktop notifications (`notify-rust`) for actionable events only, with cooldown/deduplication.
  - `systemd --user` service unit with sensible resource bounds.
- **Unix Domain Socket IPC (`$XDG_RUNTIME_DIR/safefold/daemon.sock`).**

### Exit Criteria
- Idle daemon uses **< 20 MB RAM** and **~0% CPU**; 2 Linux machines sync notes and ledgers seamlessly in the background with native notifications and zero manual `git` steps.

---

## Phase 2: Linux Desktop App & System Tray (Noob-First UX)
**Goal:** Deliver an approachable, fast desktop experience where a non-technical user goes from install to synced folder in **under 60 seconds** without ever seeing Git jargon.

### Deliverables
- **On-Demand Desktop Window (Tauri v2):**
  - **Efficiency rule:** Closing the window tears down the WebView process completely so only the tiny Rust tray + daemon remain resident (~20 MB total); clicking the tray re-opens the window cleanly.
- **System Tray Indicator:**
  - Color/state icon (*All Synced*, *Syncing*, *Offline*, *Needs Attention*) + plain-English menu (*Sync All Now*, *Pause 15m / 1h*, *Open Folder*, *Recent Changes*, *Open App*).
- **60-Second Onboarding Wizard:**
  - Step 1: 1-click GitHub login (Advanced providers collapsed underneath).
  - Step 2: Add new folder (with visual **Notes**, **Finance & Ledgers**, **Books & eBooks**, **General** recipe cards) OR check existing folders from your cloud account in one batch.
  - Dangerous-folder guards (blocks `~`, `/`, nested repos, huge raw folders with helpful prompt).
- **Dashboard, Conflict Resolver & Time Machine:**
  - Plain-English folder status (*"Synced 2 mins ago • 142 files"*).
  - Visual side-by-side **Simultaneous Edit Resolver** (highlighted diffs for text, timestamps/sizes for binaries; *Keep Mine / Keep Theirs / Keep Both*).
  - **Past Versions & Deleted Files** browser with 1-click restore.

### Exit Criteria
- A non-technical tester completes setup in < 60 seconds, syncs between two Linux machines, triggers a simultaneous edit, and resolves it cleanly via the UI with zero Git terminology shown.

---

## Phase 3: Edge-Case Hardening, Books/eBooks Automation & Linux Packaging
**Goal:** Make syncing bulletproof for messy real-world directories, large PDFs/EPUBs, and Linux desktop diversity.

### Deliverables
- **Zero-Friction Large-File & eBook Handling:**
  - *Books & eBooks* profile automatically routes PDFs/EPUBs/comics via `sync-lfs` silently—no technical prompts.
  - General folders automatically handle medium binaries smoothly and only pause + prompt in plain English when hitting host size caps (e.g. > 100 MB) or LFS quota limits.
  - Automatic `sync-lfs prune` cleans stale unreferenced cached blobs safely after confirmed upload.
- **Cross-OS Compatibility Guardrails:**
  - Case-collision blocker (`Note.md` vs `note.md`), Windows-illegal filename checker (`: * ? " < > |`), `.gitattributes` LF normalization, and `core.filemode = false`.
- **Chaos & Fault-Injection Testing:**
  - Automated tests killing daemon mid-sync, dropping network mid-upload, and holding open file descriptors.
- **Linux Packaging:**
  - AppImage, `.deb`, Arch `PKGBUILD`, and Flatpak evaluation (verifying filesystem portal UX).

### Exit Criteria
- Syncing an Obsidian vault, an `hledger` repo, and a 500 MB eBook folder stays fast, leak-free, and crash-safe across Linux distributions.

---

## Phase 4: Windows Desktop Port
**Goal:** Deliver native Windows 10/11 parity and seamless Linux ↔ Windows background sync.

### Deliverables
- **Windows Daemon, Autostart & Tray:**
  - Silent logon startup (zero console window flash), Named Pipe IPC (`\\.\pipe\safefold-<sid>`), WebView teardown on close.
- **Windows Credentials & Toasts:**
  - Windows Credential Manager + actionable WinRT Toast notifications.
- **Windows Hardening:**
  - Mandatory open-file lock handling (`ERROR_SHARING_VIOLATION` retry with backoff + *"Waiting for file to close"* status for open PDFs/spreadsheets).
  - `core.longpaths = true` + extended-length `\\?\` path handling + NTFS reserved-name checks.
- **NSIS / MSI installer + `winget` manifest.**

### Exit Criteria
- Seamless two-way sync between Linux and Windows across Notes, Ledgers, and eBooks, including gracefully waiting when a PDF or spreadsheet is open on Windows.

---

## Phase 5: Android App & Seamless Desktop ↔ Mobile Sync
**Goal:** Bring effortless sync to Android with minimal battery/storage impact and direct access for mobile note, ledger, and eBook apps.

### Deliverables
- **Rust-to-Android Native Bridge (`crates/sync-ffi`):**
  - UniFFI Kotlin bindings compiled via `cargo-ndk` (`arm64-v8a`, `armeabi-v7a`, `x86_64`) with `rustls` + pure-Rust `sync-lfs`.
- **Android Storage & App Integration (Kotlin + Jetpack Compose):**
  - Clean permission UX for `MANAGE_EXTERNAL_STORAGE` so apps like Obsidian, Markor, `personal-ledger-android`, and eBook readers read synced folders directly on disk (plus app-scoped/SAF fallback where desired).
  - 2-click onboarding checklist (matching Flow 2) with **Space-Saver (`depth=1`)** and **Download eBooks on Tap (On-Demand LFS)** enabled by default on mobile!
- **Battery-Friendly Background Engine:**
  - `WorkManager` periodic sync respecting *Wi-Fi Only* and *Pause on Battery Saver* defaults.
  - Quick Settings Tile + instant Foreground Service sync with live progress notification when the user wants immediate sync on the go.
- **Android Keystore credential storage + `NotificationChannel` alerts.**

### Exit Criteria
- Smooth 3-way sync (Linux ↔ Windows ↔ Android) for notes, ledgers, and ebooks with low battery drain, space-saving mobile storage, and clean conflict resolution.

---

## Phase 6: Ecosystem Expansion & Optional Privacy Enhancements
**Goal:** Expand hosting choices and power-user capabilities without complicating the beginner experience.

### Deliverables
- **1-Click OAuth / API wizards for GitLab, Codeberg, and self-hosted Gitea/Forgejo.**
- **Local P2P / LAN Fast-Sync Option (Optional):** Evaluate direct LAN transfer when Desktop and Phone are on the same Wi-Fi before/alongside cloud upload.
- **Optional End-to-End Encrypted Cloud Mode:** Evaluate client-side `age`/`git-remote-gcrypt` encryption for ultra-sensitive personal folders (clearly explaining trade-offs vs plain GitHub browsing).
- **One-Click Sanitized Diagnostics Export** for effortless user bug reporting.
