# Edge Cases & Noob-Friendly UX Matrix

**Core rule:** Never blame the user, never expose Git internals, silently self-heal whenever safe, and never ask a question unless human judgment is genuinely required.

---

## 1. Setup, Onboarding & Authentication Edge Cases

| Edge Case | Risk | Seamless Handling |
| :--- | :--- | :--- |
| **No Git installed on user's OS** | Setup fails or forces user to install developer tools | Built-in `libgit2`/`gix` engine works with zero external `git`. Onboarding succeeds without mentioning Git installation. |
| **No name or email configured** | Commits fail with *"Author identity unknown"* | Automatically pulled from GitHub login (using display name + GitHub `noreply` email option) — zero typing required. |
| **Developer `~/.gitconfig` already exists** | App overwrites user's work identity or triggers GPG touch prompts | Preflight respects existing identity silently and sets `commit.gpgsign = false` inside SafeFold-managed local repos so background sync never freezes waiting for pinentry/YubiKey. |
| **User picks `/` or Home (`~`) or `C:\Users\...`** | Syncs entire OS/gigabytes of app caches, hangs PC | **Dangerous Folder Guard:** Blocks root/home/system directories immediately with friendly guidance (*"Pick a specific folder like `Documents/Notes` rather than your whole Home folder."*). |
| **User picks a folder inside another synced folder** | Nested `.git` folders corrupt sync state | Blocks nested selection and explains clearly (*"This folder is already inside `Notes`, which is already syncing."*). |
| **User picks a folder with an existing work `.git`** | Background daemon auto-commits unfinished developer code! | Detects existing non-SafeFold `.git` directory and warns clearly before enabling auto-sync. |
| **User picks a huge folder (`> 1 GB` or `> 10,000 files`)** | Unexpected slow initial upload / disk spike | Pre-scan warns gently before starting: *"This folder has 12,400 files (2.1 GB). Syncing huge folders may take a while—continue or pick a smaller subfolder?"* |
| **Existing non-empty folder joined to existing cloud folder** | Local notes overwritten or mixed clumsily | Stages local files safely first, checks against cloud contents, merges non-overlapping files cleanly, and creates safe conflict copies for matching filenames with different content. |
| **Token expired / access revoked / network proxy** | Silent failures for weeks; terminal password prompt hangs daemon | Non-interactive auth fails fast, keeps local versions safe offline, switches tray icon to amber, and sends one actionable *"Sign in again to resume syncing"* notification. |

---

## 2. Filesystem, Watcher & Self-Healing Edge Cases

| Edge Case | Risk | Seamless Handling |
| :--- | :--- | :--- |
| **App typing churn (Obsidian, LibreOffice, editors)** | Commits partial saves; high CPU/battery drain | **Adaptive Debounce (`5s` quiet / `30s` ceiling)** + ignores temp files (`*.tmp`, `*.swp`, `.~lock.*`, `~$*`, `*~`) before statting. |
| **Crash / power cut leaves `.git/index.lock`** | All future syncs permanently fail | Daemon automatically checks lock age + live process PID at cycle start and self-heals stale locks silently—user never sees an error. |
| **Noisy app cache files** | `.obsidian/workspace.json`, `.DS_Store`, `Thumbs.db` trigger false conflicts | **Folder Recipes** apply smart exclusion rules automatically without exposing `.gitignore` syntax to beginners. |
| **Case-only filename mismatch (Linux -> Windows/Android)** | `Notes.md` and `notes.md` clobber each other on Windows/Android | Pre-sync check catches ASCII case collisions on Linux and offers 1-click rename (*"Windows & Android can't distinguish `Notes.md` and `notes.md`—rename one?"*). |
| **Windows-illegal characters (`: * ? " < > |`)** | Sync fails to check out files created on Linux/Android | Pre-sync portability validator catches invalid chars/trailing dots and offers 1-click safe sanitize. |
| **CRLF vs LF & executable bit noise** | Every file shows changed between Windows, Linux, and Android | Auto-sets `.gitattributes` (`* text=auto eol=lf`) and `core.filemode = false` in every managed folder. |
| **Open file locked on Windows (PDF reader, Excel)** | Sync fails with *"Access denied / sharing violation"* | Detects `ERROR_SHARING_VIOLATION`, skips that file temporarily with exponential backoff, and shows subtle *"Waiting for `budget.xlsx` to close"*—no error popup! |
| **Synced folder deleted or moved on disk** | Daemon panics or deletes all files from cloud! | **Missing-Root Guard:** If folder root or `.git` vanishes, sync pauses immediately without touching cloud data and asks *"Where did `Notes` go? Locate folder or stop syncing."* |
| **Accidental bulk delete (>30% AND >20 files)** | Misbehaving app/script wipes cloud backup | **Mass-Deletion Circuit Breaker:** Pauses upload and asks for 1-click confirmation (*"84 files were deleted from `Notes`. Sync these deletions or restore them?"*). |
| **Symlinks outside synced folder** | Broken links or unintended data leaks | Never follows external symlinks; skips safely with quiet diagnostic note. |

---

## 3. Merge Conflicts ("Simultaneous Edits")

### Design Rule: Zero Raw Conflict Markers, Zero Data Loss
1. Create local backup snapshot ref (`refs/safefold/backups/<ts>`) before merging.
2. Attempt automatic 3-way merge in memory. Non-overlapping edits (e.g., two notes added in different files or different sections) merge **silently with zero interruption**.
3. When both devices edited the exact same lines or the same binary file (PDF, EPUB, SQLite):
   - Keep **this device's copy** at the original filename (so open apps never crash or reload corrupted data).
   - Write the **other device's copy** beside it with a friendly, sortable filename:
     `notes (Copy from Pixel-8 - Jan 1, 14-32).md`
   - Commit and sync both files, log the pair in `state.db`, and notify once:
     *"Both your Laptop and Pixel-8 edited `notes.md`. Both copies were kept safely—click to choose which to keep."*
4. Visual Resolver shows highlighted blocks (no `@@` headers) for text and size/time cards for binaries, with **Keep Mine / Keep Other / Keep Both**.

---

## 4. Large Files, eBooks & Storage Efficiency

| Scenario | Poor UX (Avoided) | Noob-Friendly & Efficient UX |
| :--- | :--- | :--- |
| **User drops PDFs/EPUBs into `Books & eBooks`** | Asks *"Enable Git LFS?"* or fails push at 100 MB | **Automatic & silent:** `Books & eBooks` recipe automatically routes `*.pdf`, `*.epub`, `*.mobi`, `*.cbz`, `*.cbr` through `sync-lfs` with zero prompt! |
| **User drops a 35 MB file into `Notes`** | Pushes huge binary into Git history forever | Silently routes binaries `> 10 MB` (configurable) to large-file storage automatically if supported, keeping core repo history fast and small. |
| **File exceeds cloud cap (e.g. > 100 MB raw cap or host LFS quota)** | Cryptic `GH001` or HTTP 413 push failure | Caught *before* upload; only that file pauses with plain buttons: *"Keep on this device only"* or *"Retry later"*. Other files keep syncing! |
| **Local disk bloat (2x copy + old LFS blobs)** | 1 GB folder eats 3 GB on SSD/phone | Auto-prunes old uploaded LFS cache blobs (`sync-lfs prune`) after grace window + bounds safety backup snapshot retention + defaults Android to **Space-Saver (`depth=1`) & Download on Tap**. |

---

## 5. Offline Resilience & Quiet Notification Policy

- **Offline editing:** Local snapshots continue quietly offline; the instant OS connectivity resumes, the daemon triggers an immediate catch-up sync (no waiting for the timer).
- **Silent when healthy:** Normal uploads/downloads **never** pop up desktop notifications (only a subtle tray icon spin + updated *"Synced just now"* timestamp).
- **Notify ONLY when human action helps (with deduplication & cooldown):**
  1. Simultaneous edit kept both copies (clickable to open resolver).
  2. Oversized file / cloud quota paused a specific file.
  3. Mass-deletion circuit breaker needs confirmation.
  4. Account disconnected / sign-in expired.
  5. Synced folder moved/missing or disk full.
- Never repeat the same unresolved notification every 5 minutes—notify **once** on transition and clear automatically once fixed.
