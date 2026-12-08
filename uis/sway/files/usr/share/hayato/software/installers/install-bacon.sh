#!/usr/bin/env bash
# User-local (~/.local/bin) installer for bacon (upstream prebuilt binaries).
set -euo pipefail

DEST_DIR="${HOME}/.local/bin"
DEST_BIN="${DEST_DIR}/bacon"

if [ "${1:-}" = "--remove" ]; then
	if [ -e "$DEST_BIN" ]; then
		rm -f "$DEST_BIN"
		echo "Removed ${DEST_BIN}"
	else
		echo "${DEST_BIN} is already absent"
	fi
	exit 0
fi

if ! command -v curl >/dev/null 2>&1; then
	echo "Missing required tool: curl (install via apt)" >&2
	exit 1
fi

ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64) TARGET="aarch64-unknown-linux-gnu" ;;
	x86_64|amd64) TARGET="x86_64-unknown-linux-gnu" ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac

TMPDIR_WORK="$(mktemp -d "${TMPDIR:-/tmp}/hayato-install-bacon.XXXXXX")"
cleanup() { rm -rf "$TMPDIR_WORK"; }
trap cleanup EXIT

URL="https://dystroy.org/bacon/download/${TARGET}/bacon"
echo "Downloading bacon (${TARGET})..."
curl -fsSL --retry 2 --max-time 180 \
	-H "User-Agent: Hayato-Software/1.0" \
	"$URL" -o "${TMPDIR_WORK}/bacon"

mkdir -p "$DEST_DIR"
install -m 0755 "${TMPDIR_WORK}/bacon" "$DEST_BIN"
echo "Installed bacon -> ${DEST_BIN}"
"$DEST_BIN" --version 2>/dev/null || true
