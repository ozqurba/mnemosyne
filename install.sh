#!/usr/bin/env bash
# Build Mnemosyne and install it for this user only (no sudo):
#   ~/.local/bin/mnemosyne, an app-menu entry and an icon.
# Works with any desktop: Hyprland, Sway, GNOME, KDE, XFCE, i3…
set -euo pipefail
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"

npm ci
npm run tauri build -- --no-bundle

install -Dm755 src-tauri/target/release/mnemosyne "$HOME/.local/bin/mnemosyne"
# `mnemo push …` sends data from scripts and the shell to the open case.
ln -sf mnemosyne "$HOME/.local/bin/mnemo"
install -Dm644 src-tauri/icons/128x128.png "$HOME/.local/share/icons/hicolor/128x128/apps/mnemosyne.png"
install -Dm644 packaging/mnemosyne.svg "$HOME/.local/share/icons/hicolor/scalable/apps/mnemosyne.svg"
install -Dm644 packaging/mnemosyne.desktop "$HOME/.local/share/applications/mnemosyne.desktop"
command -v update-desktop-database >/dev/null && update-desktop-database "$HOME/.local/share/applications" || true
command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q "$HOME/.local/share/icons/hicolor" || true

echo "Installed. Start it from the app menu or run: mnemosyne"
echo "Open a case directly: mnemosyne --case <slug>"
echo "Send data from the shell: mnemo push --help"
