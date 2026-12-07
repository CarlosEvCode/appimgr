#!/usr/bin/env bash
set -euo pipefail

REPO="CarlosEvCode/appimgr"
BIN_NAME="appimgr"
VERSION="${1:-latest}"
ARCH="$(uname -m)"

case "$ARCH" in
  x86_64|amd64) ASSET="appimgr-x86_64-unknown-linux-gnu" ;;
  *) echo "Unsupported architecture: $ARCH (currently available: x86_64)" >&2; exit 1 ;;
esac

command -v curl >/dev/null || { echo "curl is required" >&2; exit 1; }
command -v sha256sum >/dev/null || { echo "sha256sum is required" >&2; exit 1; }

if [[ "$VERSION" == "latest" ]]; then
  RELEASE_URL="https://api.github.com/repos/$REPO/releases/latest"
else
  RELEASE_URL="https://api.github.com/repos/$REPO/releases/tags/$VERSION"
fi

TMP_DIR="$(mktemp -d)"
trap 'rm -rf "$TMP_DIR"' EXIT
curl -fsSL "$RELEASE_URL" -o "$TMP_DIR/release.json"
ASSET_URL="$(ASSET="$ASSET" python -c 'import json,os,sys; assets=json.load(open(sys.argv[1])).get("assets",[]); print(next((a["browser_download_url"] for a in assets if a["name"] == os.environ["ASSET"]), ""))' "$TMP_DIR/release.json")"
[[ -n "$ASSET_URL" ]] || { echo "Release does not contain $ASSET" >&2; exit 1; }

curl -fL "$ASSET_URL" -o "$TMP_DIR/$ASSET"
CHECKSUM_URL="$(ASSET="$ASSET" python -c 'import json,os,sys; assets=json.load(open(sys.argv[1])).get("assets",[]); name=os.environ["ASSET"]+".sha256"; print(next((a["browser_download_url"] for a in assets if a["name"] == name), ""))' "$TMP_DIR/release.json")"
[[ -n "$CHECKSUM_URL" ]] || { echo "Release checksum is missing" >&2; exit 1; }
curl -fsSL "$CHECKSUM_URL" -o "$TMP_DIR/checksum"
(cd "$TMP_DIR" && sha256sum -c checksum)
file "$TMP_DIR/$ASSET" | grep -q 'ELF 64-bit' || { echo "Downloaded binary is not a Linux ELF executable" >&2; exit 1; }

PREFIX="${PREFIX:-$HOME/.local}"
install -Dm755 "$TMP_DIR/$ASSET" "$PREFIX/bin/$BIN_NAME"
echo "Installed $BIN_NAME to $PREFIX/bin/$BIN_NAME"
echo "Run: $BIN_NAME --help"
