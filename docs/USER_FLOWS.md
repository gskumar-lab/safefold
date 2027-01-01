# User Flows & Zero-Jargon UX Specification

**Goal:** Anyone who knows how to install an app and open a folder should be able to set up multi-device sync in **under 60 seconds** without ever encountering Git concepts.

---

## 1. UI Terminology Guide (Strict Jargon Ban)

Developers see Git internally; users see plain everyday concepts:

| Internal Git Concept | NEVER Show in Primary UI | User-Facing Copy |
| :--- | :--- | :--- |
| Repository | `repo`, `repository`, `remote` | **Synced Folder** / **Cloud Backup** |
| Commit | `commit`, `SHA`, `stage` | **Saved Snapshot** / **Version** |
| Push / Pull / Fetch | `push`, `pull`, `fetch`, `fast-forward` | **Upload** / **Download** / **Syncing** |
| Merge Conflict | `merge conflict`, `HEAD`, `ours/theirs` | **Simultaneous Edit (Both Copies Kept)** |
| `.gitignore` | `.gitignore`, `ignore patterns` | **Files Kept on This Device Only** |
| Git LFS | `LFS`, `pointer`, `smudge/clean` | **Large-File Cloud Storage** |
| Shallow Clone | `depth=1`, `treeless clone` | **Space-Saver Mode** |
| `user.name` / `user.email` | `git config user.email` | **Your Device/Author Name** (auto-filled) |

*(Power users can optionally toggle **"Show Technical Details"** in Settings -> Advanced to inspect commit hashes, remote URLs, and raw logs.)*

---

## 2. Core User Journeys

### Flow 1: First-Time Setup (< 60 Seconds, 3 Steps)
1. **Invisible System Check (Automatic, ~50ms):**
   - App silently checks for existing Git config/credentials in the background.
   - Noob user sees **zero** error prompts if `git` isn't installed—the built-in engine handles everything.
   - *(Developer bonus: If `~/.gitconfig` already has `name` + `email`, it silently pre-fills them; if absent, it derives them automatically from GitHub sign-in without asking the user to type an email!)*
2. **Step 1 — Connect Your Cloud Account:**
   - Single prominent button: **"Continue with GitHub (Free Private Cloud)"**
   - Displays a large 8-character code (`ABCD-1234`), copies it automatically to clipboard, and opens the browser login page in 1 click.
   - Subtle bottom link: *"Use another provider (GitLab, Gitea, Custom Server)"* (collapsed so beginners aren't overwhelmed).
3. **Step 2 — Add Your First Folder:**
   - Two big cards: **"Sync a folder on this PC"** vs **"Download a folder from another device"**.
   - Pick or create a folder (e.g., `~/Documents/Notes`).
   - Pick a **Folder Recipe** (*Notes*, *Finance & Ledgers*, *Books & eBooks*, *General*) — pre-sets ignore rules and large-file handling automatically.
4. **Step 3 — Done! (Non-Blocking):**
   - Immediately transitions to the Dashboard while initial upload runs in the background.
   - User gets a single quiet confirmation: *"Notes is now backed up and syncing automatically."*

---

### Flow 2: Connecting a 2nd Device (New PC or Phone, 2 Clicks)
**Pain point avoided:** Users should NEVER have to paste URLs or repeat folder setup one by one on their phone or second laptop.

1. Install app on Device #2 -> click **"Continue with GitHub"**.
2. App automatically queries the user's cloud manifest / tagged folders and shows a single unified checklist:
   - `[x] Notes` *(142 files • 4 MB)* -> Save to `Documents/Notes`
   - `[x] Finances` *(18 files • 1 MB)* -> Save to `Documents/Finances`
   - `[ ] Books & eBooks` *(24 files • 480 MB)* -> **Space-Saver (Download books when opened)** *(default ON for mobile!)*
3. User taps **"Start Syncing Selected"** -> all chosen folders configure and sync automatically in parallel.

---

### Flow 3: Everyday Background Sync (Zero Friction)
- User edits notes in Obsidian or adds an expense in their ledger app.
- Background daemon waits quietly until typing pauses (`~5s` debounce), groups the edits into one clean snapshot (`"Updated 3 files on Laptop"`), and uploads silently.
- **No popup spam:** Tray icon subtly animates while syncing and settles back to green checkmark (`"All synced • Just now"`).
- When another device uploads changes, lightweight remote check detects the change and downloads silently within seconds/minutes.

---

### Flow 4: Dropping a Large Book / PDF / eBook
- **Case A (Books folder or file 10–95 MB):**
  - App automatically routes the PDF/EPUB through Large-File Cloud Storage in the background.
  - **Zero interruption**—no scary "Git LFS" dialog!
- **Case B (File exceeds host cap, e.g., > 100 MB on standard Git or host LFS quota reached):**
  - Pauses *only that file* (other files keep syncing normally!).
  - Single clear notification: *"`Encyclopedia.pdf` (140 MB) is too large for free standard sync."*
  - Plain buttons:
    - **Keep on this device only** (leaves file right where it is, skips cloud upload)
    - **Use Large-File Cloud Storage** (if supported by host and within quota)
    - **Learn why / Change limit**

---

### Flow 5: Simultaneous Edit ("Conflict") Resolution
- Scenario: User edits `expenses.ledger` on Phone while offline, and also edits it on Linux Laptop.
- **What happens automatically:**
  1. Neither device loses data; no `<<<<<<<` markers are ever written into `expenses.ledger`.
  2. Laptop keeps its own version at `expenses.ledger` and places Phone's version right next to it: `expenses (Copy from Pixel-8 - Jan 1, 14-32).ledger`.
  3. Tray shows a badge (`1 item needs review`) + one clear notification.
- **Resolution Screen:**
  - Shows a side-by-side plain visual comparison (for text/Markdown/ledgers: highlighted green/amber blocks, NO raw diff symbols; for binaries/PDFs: modified time, device name, file size).
  - Three simple actions:
    - **Keep This Device's Version**
    - **Keep Other Device's Version**
    - **Keep Both Files**

---

### Flow 6: Recovering an Accidentally Deleted or Broken File ("Time Machine")
- User clicks a folder -> **"Past Versions & Deleted Files"**.
- Clean timeline grouped by day & device (*"Today, 2:15 PM — Laptop — Changed `january.ledger`, `notes.md`"*).
- Toggle: **"Show deleted files only"**.
- Clicking **"Restore This Version"** brings back the exact file immediately (safely keeping the current copy too if desired).

---

### Flow 7: Pausing, Unlinking & Safety Guards
- **Quick Pause:** Tray menu -> *Pause Syncing (15 mins / 1 hour / Until I turn it back on)*.
- **Stop Syncing a Folder:** Clear reassurance text before confirming: *"This only stops cloud syncing. All files on your computer stay right where they are."*
- **Dangerous Folder Guards (Preventing Noob Disasters):**
  - Blocks selecting `/`, Home root (`~`), `C:\Users\<name>`, system folders, or nested folders inside an already-synced folder.
  - Warns before adding unusually huge folders (`> 1 GB` or `> 10,000 files`): *"This folder has 12,400 files (2.1 GB). Syncing huge folders may be slow—consider syncing a specific subfolder instead."*
  - Detects existing developer `.git` repos and warns before taking over auto-syncing.
