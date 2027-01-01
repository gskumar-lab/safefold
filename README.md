# SafeFold (Working Title)

A **zero-jargon, lightweight, local-first folder sync app** powered by Git — built so everyday users get Dropbox/iCloud-like simplicity while keeping **100% ownership of plain local files**, **full version history**, and **zero vendor lock-in or subscriptions**.

Whether you are syncing Markdown notes, personal finance ledgers, expense trackers, cheatsheets, or ebooks, **you pick a folder and it just syncs**—quietly in the background across **Linux, Windows, and Android**.

---

## Core Design Pillars

### 1. Completely Noob-Friendly UX (Zero Git Jargon)
- **Under-60-second setup:** No terminal commands, no manual Git installation, no SSH key generation, no configuring emails.
- **No Git vocabulary in the UI:** Users see *"Synced Folder"*, *"Saved Version"*, *"Simultaneous Edit"*, and *"Large-File Cloud Storage"*—never `repository`, `commit`, `rebase`, `HEAD`, `LFS`, or `<<<<<<<`.
- **2-click 2nd-device setup:** Sign in on a new PC or phone and check the folders you want to bring over—paths and rules are pre-configured automatically.
- **Self-healing by default:** Stale locks, temporary editor churn, brief offline drops, and non-overlapping concurrent edits resolve silently without bothering the user.

### 2. High Efficiency (Light on Battery, RAM, Disk & Bandwidth)
- **Near-zero idle footprint:** Background daemon blocks on native OS filesystem watchers (`~15–20 MB` RAM, `~0%` CPU when idle). Desktop GUI WebView closes completely when minimized to the tray and re-opens on demand.
- **Smart remote checks:** Uses lightweight conditional ETag (`304 Not Modified`) / protocol-v2 `ls-refs` tip checks so background polling downloads ~200 bytes instead of running heavy Git fetches when nothing changed.
- **Disk bloat protection:** Automatically routes large binaries (PDFs, EPUBs, media) through large-file cloud storage, prunes old local blob caches safely after upload, bounds backup snapshot history, and uses shallow (`depth=1`) clones on mobile.

### 3. Non-Destructive Safety Net
- Every sync captures a local safety snapshot before modifying files.
- Simultaneous edits on two devices never inject `<<<<<<<` markers or overwrite work—both copies are preserved cleanly with a plain-English visual resolver.
- Mass-deletion and missing-folder circuit breakers prevent accidental sync wipes.

---

## Target Use Cases

| Folder Recipe | Examples | Automatic Smart Behavior |
| :--- | :--- | :--- |
| **Notes** | Obsidian, Logseq, Markor, `.md` vaults | Debounced saves while typing, ignores noisy UI cache (`workspace*.json`), fast conflict-safe syncing |
| **Finance & Ledgers** | `hledger`, `beancount`, expense CSVs, receipts | High-integrity snapshots, strict zero-deletion guardrails, instant sync on entry |
| **Books & Cheatsheets** | PDFs, EPUBs, reference docs | Automatic large-file cloud storage, mobile defaults to *Download on tap* to save phone storage |
| **General Folder** | Any personal documents | Smart OS-junk filtering, cross-platform filename checks, zero-config backups |

---

## Planning Documents

- [**docs/USER_FLOWS.md**](./docs/USER_FLOWS.md) — End-to-end noob user journeys, screen flows, and the UI no-jargon terminology guide.
- [**ROADMAP.md**](./ROADMAP.md) — Phased rollout across Linux, Windows, and Android with milestones and exit criteria.
- [**docs/ARCHITECTURE.md**](./docs/ARCHITECTURE.md) — Rust core, daemon IPC, invisible Git setup, GitHub Device Flow, efficiency budgets, and LFS architecture.
- [**docs/EDGE_CASES_AND_UX.md**](./docs/EDGE_CASES_AND_UX.md) — Comprehensive matrix of setup, filesystem, conflict, large-file, and notification edge cases.
- [**docs/PLATFORM_PLAN.md**](./docs/PLATFORM_PLAN.md) — Platform-specific engineering & packaging plans for Linux, Windows, and Android.
