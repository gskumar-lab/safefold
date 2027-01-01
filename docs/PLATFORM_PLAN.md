# Platform-by-Platform Implementation Plan

Platforms are developed sequentially (**Linux -> Windows -> Android**) on top of shared `sync-core`, `sync-lfs`, and `sync-auth`, ensuring each OS gets native ergonomics and optimal battery/memory behavior.

---

## 1. Linux Desktop (Phases 1–3)

### Daemon, Tray & On-Demand UI
- **Autostart Daemon:** `systemd --user` service (`safefold-daemon.service`) enabled cleanly during onboarding, with conservative scheduling priority (`Nice=10`) so background sync never causes UI/audio stutter.
- **On-Demand GUI Window (Tauri v2):** Tray icon runs inside a lightweight Rust process (`~15–20 MB` RAM total with daemon). Closing the dashboard/wizard **destroys the WebView** rather than keeping WebKitGTK resident.
- **IPC:** Unix Domain Socket at `$XDG_RUNTIME_DIR/safefold/daemon.sock` (`0600`).

### System & Desktop Integration
- **File Watching:** `inotify` (`notify` crate) with pre-stat ignore filtering. Preflight checks `/proc/sys/fs/inotify/max_user_watches` and gently advises if user syncs enormous trees near the kernel limit.
- **XDG Compliance:**
  - Config: `$XDG_CONFIG_HOME/safefold/config.toml`
  - State & rotating logs: `$XDG_STATE_HOME/safefold/` (capped log size so logs never fill disk)
  - Cache: `$XDG_CACHE_HOME/safefold/`
- **Credentials:** Freedesktop Secret Service (`org.freedesktop.secrets`: GNOME Keyring, KWallet, KeePassXC). Detects missing secret-service daemon on minimal WMs and offers clean fallback guidance.
- **Tray & Notifications:** `StatusNotifierItem` (SNI) / `libappindicator` (GNOME, KDE, Hyprland/Waybar, Sway) + D-Bus desktop notifications with clickable actions (*"Review Simultaneous Edit"*, *"Open Folder"*).
- **Packaging:** AppImage, `.deb`, Arch `PKGBUILD`, plus Flatpak portal feasibility check.

---

## 2. Windows Desktop (Phase 4)

### Daemon, Tray & On-Demand UI
- **Silent Startup:** Background tray/daemon launched cleanly at user logon (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` or Task Scheduler) with **zero console window flicker**.
- **On-Demand GUI:** Same Tauri v2 WebView lifecycle (destroyed on close, tray stays ~15–20 MB).
- **IPC:** Named Pipe (`\\.\pipe\safefold-<sid>`).

### Windows Integration & Hardening
- **Credentials & Notifications:** Windows Credential Manager + actionable WinRT Toast notifications.
- **Exclusive Open-File Locks:** Apps like Excel, Acrobat, and SQLite viewers lock open files (`ERROR_SHARING_VIOLATION`). Daemon catches this gracefully, backs off silently, and shows *"Waiting for `<file>` to close"* instead of popping error alerts.
- **Path & Filename Safety:** Enables `core.longpaths = true`, uses extended `\\?\` paths in Rust where needed, and validates NTFS reserved filenames (`CON`, `PRN`, `AUX`, `NUL`, `COM1–9`, `LPT1–9`).
- **Packaging:** NSIS / MSI installer + `winget` manifest.

---

## 3. Android (Phase 5)

### Native Core & Bridge
- **UniFFI Bridge (`crates/sync-ffi`):** Cross-compiled with `cargo-ndk` to `libsafefold_ffi.so` (`arm64-v8a`, `armeabi-v7a`, `x86_64`), bundling `rustls` + pure-Rust `sync-lfs` (zero external `git` binaries).

### Storage Access & Mobile-First Efficiency
- **Shared App Folders:** Requests `MANAGE_EXTERNAL_STORAGE` with a clear plain-English rationale screen so apps like Obsidian, Markor, `personal-ledger-android`, and eBook readers can edit synced files directly in place (with app-scoped storage option if preferred).
- **Space-Saver Mode (ON by default):**
  - Uses shallow clones (`depth=1`) so phones don't download years of commit history.
  - **On-Demand eBooks & Large Files:** Shows full file list in Books folders while downloading large PDFs/EPUBs only when opened or pinned offline, and runs automatic local cache pruning.
- **Battery & Network Respect:**
  - `WorkManager` periodic sync (configurable 15m / 30m / 1h / manual) defaulting to **Wi-Fi Only for large files** and **Pause on Battery Saver**.
  - Quick Settings Tile + **"Sync Now"** button running via Foreground Service with subtle progress notification so Android doesn't kill initial downloads mid-way.
- **Security & Distribution:** Android `Keystore`-backed token storage + `NotificationChannel` alerts; distributed as signed APK (GitHub Releases / Obtainium / F-Droid compatible, zero Play Services dependency).

---

## 4. Cross-Platform Feature Parity Matrix

| Capability | Linux (Phases 1–3) | Windows (Phase 4) | Android (Phase 5) |
| :--- | :---: | :---: | :---: |
| Invisible Git setup & preflight | Yes | Yes | Yes (embedded core) |
| 1-Click GitHub login & private cloud setup | Yes | Yes | Yes |
| 2-Click 2nd-device folder checklist | Yes | Yes | Yes |
| Zero-jargon UI + Folder Recipes | Yes | Yes | Yes |
| Lightweight ETag / `ls-refs` polling | Yes | Yes | Yes |
| Quiet background sync + actionable alerts | Yes (D-Bus) | Yes (WinRT Toast) | Yes (`NotificationChannel`) |
| Safe Keep-Both Simultaneous Edit Resolver | Yes | Yes | Yes |
| Auto Large-File Storage & Cache Pruning | Yes | Yes | Yes (+ On-Demand eBooks) |
| Space-Saver (`depth=1`) & Time Machine | Optional | Optional | Default ON (lazy history) |
| Cross-OS Case & Filename Guardrails | Yes | Yes | Yes |
