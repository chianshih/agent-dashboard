#!/usr/bin/env bash
# Per-user install. Keep the executable path stable for CLI hooks and workers.
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Linux ]] || { echo "Linux only" >&2; exit 1; }
id=local.michael.dashboard
data="${XDG_DATA_HOME:-$HOME/.local/share}"
bin="$HOME/.local/bin/agent-dashboard"
apps="$data/applications"
icons="$data/icons/hicolor"
target="${CARGO_TARGET_DIR:-src-tauri/target}/release/claude-dashboard"
npm run tauri build -- --no-bundle
"$target" --version
mkdir -p "$(dirname "$bin")" "$apps" "$icons/scalable/apps" "$icons/256x256/apps"
temp=$(mktemp -d)
trap 'rm -rf "$temp"' EXIT
entry="$temp/$id.desktop"
while IFS= read -r line; do
  if [[ $line == Exec=* ]]; then printf 'Exec="%s"\n' "$bin"; else printf '%s\n' "$line"; fi
done < "scripts/$id.desktop" > "$entry"
if command -v desktop-file-validate >/dev/null; then desktop-file-validate "$entry"; fi
# Rename atomically so running missions can finish on the previous executable.
staged=$(mktemp "$bin.XXXXXXXX")
trap 'rm -rf "$temp"; rm -f "$staged"' EXIT
install -m755 "$target" "$staged"
mv -Tf "$staged" "$bin"
install -m644 src-tauri/icons/agent-dashboard.svg "$icons/scalable/apps/$id.svg"
install -m644 src-tauri/icons/icon.png "$icons/256x256/apps/$id.png"
install -m644 "$entry" "$apps/$id.desktop"
if command -v gtk-update-icon-cache >/dev/null; then gtk-update-icon-cache -qtf "$icons"; fi
if command -v update-desktop-database >/dev/null; then update-desktop-database "$apps"; fi
echo "Installed $bin and $apps/$id.desktop"
