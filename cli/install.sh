#!/usr/bin/env bash
set -euo pipefail

dest=/usr/local/bin/aoc
if mkdir -p "$(dirname "$dest")" 2>/dev/null && [ -w "$(dirname "$dest")" ]; then
  install -m 755 "$1" "$dest"
else
  sudo mkdir -p "$(dirname "$dest")"
  sudo install -m 755 "$1" "$dest"
fi
echo "Installed $dest"
