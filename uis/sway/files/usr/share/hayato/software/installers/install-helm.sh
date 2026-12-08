#!/usr/bin/env bash
# User-local (~/.local/bin/helm) installer using official get.helm.sh releases.
set -euo pipefail

DEST_DIR="${HOME}/.local/bin"
DEST_BIN="${DEST_DIR}/helm"

if [ "${1:-}" = "--remove" ]; then
	if [ -e "$DEST_BIN" ]; then
		rm -f "$DEST_BIN"
		echo "Removed ${DEST_BIN}"
	else
		echo "${DEST_BIN} is already absent"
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
	aarch64|arm64) HELM_ARCH="arm64" ;;
	x86_64|amd64) HELM_ARCH="amd64" ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac

TMPDIR_WORK="$(mktemp -d "${TMPDIR:-/tmp}/hayato-install-helm.XXXXXX")"
cleanup() { rm -rf "$TMPDIR_WORK"; }
trap cleanup EXIT

echo "Querying latest release from helm/helm..."
TAG="$(curl -fsSL --retry 2 --max-time 30 \
	-H "Accept: application/vnd.github+json" \
	-H "User-Agent: Hayato-Software/1.0" \
	"https://api.github.com/repos/helm/helm/releases/latest" \
	| jq -r '.tag_name // empty')"

if [ -z "$TAG" ]; then
	echo "Failed to determine latest Helm release tag" >&2
	exit 1
fi

ARCHIVE_NAME="helm-${TAG}-linux-${HELM_ARCH}.tar.gz"
URL="https://get.helm.sh/${ARCHIVE_NAME}"
CS_URL="${URL}.sha256sum"
ARCHIVE="${TMPDIR_WORK}/${ARCHIVE_NAME}"
CS_FILE="${TMPDIR_WORK}/checksum.sha256sum"

echo "Downloading ${ARCHIVE_NAME}..."
curl -fsSL --retry 2 --max-time 180 \
	-H "User-Agent: Hayato-Software/1.0" \
	"$URL" -o "$ARCHIVE"

if curl -fsSL --max-time 30 -H "User-Agent: Hayato-Software/1.0" "$CS_URL" -o "$CS_FILE" 2>/dev/null; then
	echo "Verifying SHA-256 checksum..."
	EXPECTED="$(awk 'NR == 1 { print $1 }' "$CS_FILE")"
	ACTUAL="$(sha256sum "$ARCHIVE" | awk '{print $1}')"
	if [ -n "$EXPECTED" ] && [ "$ACTUAL" != "$EXPECTED" ]; then
		echo "Checksum mismatch for ${ARCHIVE_NAME}: expected ${EXPECTED}, got ${ACTUAL}" >&2
		exit 1
	fi
	echo "SHA-256 verified: ${ACTUAL}"
fi

EXTRACT_DIR="${TMPDIR_WORK}/extract"
mkdir -p "$EXTRACT_DIR"
tar -xzf "$ARCHIVE" -C "$EXTRACT_DIR"

FOUND_BIN="$(find "$EXTRACT_DIR" -type f -name helm | head -n 1)"
if [ -z "$FOUND_BIN" ]; then
	echo "Could not locate binary 'helm' inside ${ARCHIVE_NAME}" >&2
	exit 1
fi

mkdir -p "$DEST_DIR"
install -m 0755 "$FOUND_BIN" "$DEST_BIN"
echo "Installed helm (${TAG}) -> ${DEST_BIN}"
"$DEST_BIN" version --short 2>/dev/null || true
