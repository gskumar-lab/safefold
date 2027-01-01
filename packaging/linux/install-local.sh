#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"

echo "Building Rust binaries (safefold, safefold-tray)..."
cargo build --release --manifest-path "$ROOT_DIR/Cargo.toml" -p sync-cli -p sync-tray

echo "Building Qt 6 desktop app (safefold-desktop)..."
cmake -S "$ROOT_DIR/apps/desktop" -B "$ROOT_DIR/apps/desktop/build" -DCMAKE_BUILD_TYPE=Release
cmake --build "$ROOT_DIR/apps/desktop/build" -j"$(nproc)"

install -d -m 0755 "$HOME/.local/bin" \
  "$HOME/.local/share/applications" \
  "$HOME/.config/autostart" \
  "$HOME/.config/systemd/user"

install -m 0755 "$ROOT_DIR/target/release/safefold" "$HOME/.local/bin/safefold"
install -m 0755 "$ROOT_DIR/target/release/safefold-tray" "$HOME/.local/bin/safefold-tray"
install -m 0755 "$ROOT_DIR/apps/desktop/build/safefold-desktop" "$HOME/.local/bin/safefold-desktop"

install -m 0644 "$ROOT_DIR/packaging/linux/safefold.desktop" "$HOME/.local/share/applications/safefold.desktop"
install -m 0644 "$ROOT_DIR/packaging/linux/safefold-tray.desktop" "$HOME/.config/autostart/safefold-tray.desktop"
install -m 0644 "$ROOT_DIR/packaging/linux/safefold-daemon.service" "$HOME/.config/systemd/user/safefold-daemon.service"

echo "Installed to ~/.local/bin. Enable background service with:"
echo "  systemctl --user daemon-reload && systemctl --user enable --now safefold-daemon.service"
