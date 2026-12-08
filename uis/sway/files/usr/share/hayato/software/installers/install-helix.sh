#!/usr/bin/env bash
# User-local (~/.local/bin/hx + ~/.config/helix/runtime) installer for Helix.
set -euo pipefail

DEST_DIR="${HOME}/.local/bin"
DEST_BIN="${DEST_DIR}/hx"
RUNTIME_DIR="${XDG_CONFIG_HOME:-${HOME}/.config}/helix/runtime"

if [ "${1:-}" = "--remove" ]; then
	if [ -e "$DEST_BIN" ]; then
		rm -f "$DEST_BIN"
		echo "Removed ${DEST_BIN}"
	else
		echo "${DEST_BIN} is already absent"
	fi
	if [ -d "$RUNTIME_DIR" ]; then
		rm -rf "$RUNTIME_DIR"
		echo "Removed ${RUNTIME_DIR}"
	fi
	exit 0
fi

for tool in curl jq tar; do
	if ! command -v "$tool" >/dev/null 2>&1; then
		echo "Missing required tool: $tool (install via apt)" >&2
		exit 1
	fi
done

ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64) ASSET_RE='^helix-.*-aarch64-linux\.tar\.xz$' ;;
	x86_64|amd64) ASSET_RE='^helix-.*-x86_64-linux\.tar\.xz$' ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac

TMPDIR_WORK="$(mktemp -d "${TMPDIR:-/tmp}/hayato-install-helix.XXXXXX")"
cleanup() { rm -rf "$TMPDIR_WORK"; }
trap cleanup EXIT

echo "Querying latest release from helix-editor/helix..."
RELEASE_JSON="${TMPDIR_WORK}/release.json"
curl -fsSL --retry 2 --max-time 30 \
	-H "Accept: application/vnd.github+json" \
	-H "User-Agent: Hayato-Software/1.0" \
	"https://api.github.com/repos/helix-editor/helix/releases/latest" \
	-o "$RELEASE_JSON"

TAG="$(jq -r '.tag_name // empty' "$RELEASE_JSON")"
ASSET_URL="$(jq -r --arg re "$ASSET_RE" '.assets[] | select(.name | test($re; "i")) | .browser_download_url' "$RELEASE_JSON" | head -n 1)"
ASSET_NAME="$(jq -r --arg re "$ASSET_RE" '.assets[] | select(.name | test($re; "i")) | .name' "$RELEASE_JSON" | head -n 1)"

if [ -z "$ASSET_URL" ] || [ -z "$ASSET_NAME" ]; then
	echo "No release asset matching /${ASSET_RE}/ found for helix-editor/helix (${TAG:-unknown})" >&2
	exit 1
fi

echo "Downloading ${ASSET_NAME} (${TAG})..."
ARCHIVE="${TMPDIR_WORK}/${ASSET_NAME}"
curl -fsSL --retry 2 --max-time 180 \
	-H "User-Agent: Hayato-Software/1.0" \
	"$ASSET_URL" -o "$ARCHIVE"

EXTRACT_DIR="${TMPDIR_WORK}/extract"
mkdir -p "$EXTRACT_DIR"
tar -xJf "$ARCHIVE" -C "$EXTRACT_DIR"

FOUND_BIN="$(find "$EXTRACT_DIR" -type f -name hx | head -n 1)"
FOUND_RUNTIME="$(find "$EXTRACT_DIR" -type d -name runtime | head -n 1)"
if [ -z "$FOUND_BIN" ]; then
	echo "Could not locate binary 'hx' inside ${ASSET_NAME}" >&2
	exit 1
fi

mkdir -p "$DEST_DIR"
install -m 0755 "$FOUND_BIN" "$DEST_BIN"

if [ -n "$FOUND_RUNTIME" ]; then
	mkdir -p "$(dirname "$RUNTIME_DIR")"
	rm -rf "$RUNTIME_DIR"
	cp -a "$FOUND_RUNTIME" "$RUNTIME_DIR"
	echo "Installed Helix runtime -> ${RUNTIME_DIR}"
fi

echo "Installed hx (${TAG}) -> ${DEST_BIN}"
"$DEST_BIN" --version 2>/dev/null || true
