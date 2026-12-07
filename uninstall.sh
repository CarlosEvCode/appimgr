#!/usr/bin/env bash
set -euo pipefail

PREFIX="${PREFIX:-$HOME/.local}"
BIN="$PREFIX/bin/appimgr"
if [[ -f "$BIN" ]]; then
  rm -f -- "$BIN"
  echo "Removed $BIN"
else
  echo "appimgr is not installed at $BIN"
fi
echo "Managed AppImages and their data were preserved. To remove them too, run: appimgr uninstall --purge --yes"
