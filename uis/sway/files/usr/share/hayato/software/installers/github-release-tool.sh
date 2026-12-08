#!/usr/bin/env bash
# Shared user-local (~/.local/bin) GitHub Release installer for Hayato Software
# tools not packaged in Debian APT. Zero root required.
set -euo pipefail

usage() {
	echo "usage: $0 --repo OWNER/REPO --bin NAME --asset-regex REGEX [--checksum-regex REGEX] [--remove]" >&2
	exit 2
}

REPO=""
BIN_NAME=""
ASSET_RE=""
CHECKSUM_RE=""
DO_REMOVE=0

while [ $# -gt 0 ]; do
	case "$1" in
		--repo) REPO="${2:-}"; shift 2 ;;
		--bin) BIN_NAME="${2:-}"; shift 2 ;;
		--asset-regex) ASSET_RE="${2:-}"; shift 2 ;;
		--checksum-regex) CHECKSUM_RE="${2:-}"; shift 2 ;;
		--remove) DO_REMOVE=1; shift ;;
		*) usage ;;
	esac
done

[ -n "$BIN_NAME" ] || usage

DEST_DIR="${HOME}/.local/bin"
DEST_BIN="${DEST_DIR}/${BIN_NAME}"

if [ "$DO_REMOVE" -eq 1 ]; then
	if [ -e "$DEST_BIN" ]; then
		rm -f "$DEST_BIN"
		echo "Removed ${DEST_BIN}"
	else
		echo "${DEST_BIN} is already absent"
	fi
	exit 0
fi

[ -n "$REPO" ] && [ -n "$ASSET_RE" ] || usage

for tool in curl jq; do
	if ! command -v "$tool" >/dev/null 2>&1; then
		echo "Missing required tool: $tool (install via apt)" >&2
		exit 1
	fi
done

TMPDIR_WORK="$(mktemp -d "${TMPDIR:-/tmp}/hayato-install-${BIN_NAME}.XXXXXX")"
cleanup() { rm -rf "$TMPDIR_WORK"; }
trap cleanup EXIT

API_URL="https://api.github.com/repos/${REPO}/releases/latest"
echo "Querying latest release from ${REPO}..."
RELEASE_JSON="${TMPDIR_WORK}/release.json"
curl -fsSL --retry 2 --max-time 30 \
	-H "Accept: application/vnd.github+json" \
	-H "User-Agent: Hayato-Software/1.0" \
	"$API_URL" -o "$RELEASE_JSON"

TAG="$(jq -r '.tag_name // empty' "$RELEASE_JSON")"
ASSET_URL="$(jq -r --arg re "$ASSET_RE" '
	.assets[]
	| select(.name | test($re; "i"))
	| .browser_download_url
' "$RELEASE_JSON" | head -n 1)"
ASSET_NAME="$(jq -r --arg re "$ASSET_RE" '
	.assets[]
	| select(.name | test($re; "i"))
	| .name
' "$RELEASE_JSON" | head -n 1)"

if [ -z "$ASSET_URL" ] || [ -z "$ASSET_NAME" ]; then
	echo "No release asset matching /${ASSET_RE}/ found for ${REPO} (${TAG:-unknown})" >&2
	exit 1
fi

echo "Downloading ${ASSET_NAME} (${TAG})..."
ARCHIVE="${TMPDIR_WORK}/${ASSET_NAME}"
curl -fsSL --retry 2 --max-time 180 \
	-H "User-Agent: Hayato-Software/1.0" \
	"$ASSET_URL" -o "$ARCHIVE"

if [ -n "$CHECKSUM_RE" ]; then
	CS_URL="$(jq -r --arg re "$CHECKSUM_RE" '
		.assets[]
		| select(.name | test($re; "i"))
		| .browser_download_url
	' "$RELEASE_JSON" | head -n 1)"
	if [ -n "$CS_URL" ]; then
		echo "Verifying SHA-256 checksum..."
		CS_FILE="${TMPDIR_WORK}/checksums.txt"
		curl -fsSL --max-time 30 -H "User-Agent: Hayato-Software/1.0" "$CS_URL" -o "$CS_FILE"
		EXPECTED="$(awk -v f="$ASSET_NAME" '$2 == f || $2 == ("*" f) || $2 == ("./" f) { print $1; exit }' "$CS_FILE")"
		if [ -z "$EXPECTED" ] && [ "$(wc -l < "$CS_FILE")" -le 2 ]; then
			CANDIDATE="$(awk 'NR == 1 { print $1 }' "$CS_FILE")"
			case "$CANDIDATE" in
				[0-9a-fA-F]*)
					if [ "${#CANDIDATE}" -eq 64 ]; then
						EXPECTED="$CANDIDATE"
					fi
					;;
			esac
		fi
		if [ -n "$EXPECTED" ]; then
			ACTUAL="$(sha256sum "$ARCHIVE" | awk '{print $1}')"
			if [ "$ACTUAL" != "$EXPECTED" ]; then
				echo "Checksum mismatch for ${ASSET_NAME}: expected ${EXPECTED}, got ${ACTUAL}" >&2
				exit 1
			fi
			echo "SHA-256 verified: ${ACTUAL}"
		fi
	fi
fi

EXTRACT_DIR="${TMPDIR_WORK}/extract"
mkdir -p "$EXTRACT_DIR"

case "$ASSET_NAME" in
	*.tar.gz|*.tgz)
		tar -xzf "$ARCHIVE" -C "$EXTRACT_DIR"
		;;
	*.tar.xz)
		tar -xJf "$ARCHIVE" -C "$EXTRACT_DIR"
		;;
	*.gz)
		gzip -dc "$ARCHIVE" > "${EXTRACT_DIR}/${BIN_NAME}"
		;;
	*.zip)
		if command -v unzip >/dev/null 2>&1; then
			unzip -q "$ARCHIVE" -d "$EXTRACT_DIR"
		elif command -v python3 >/dev/null 2>&1; then
			python3 -m zipfile -e "$ARCHIVE" "$EXTRACT_DIR"
		else
			echo "Missing unzip or python3 to extract ${ASSET_NAME}" >&2
			exit 1
		fi
		;;
	*)
		cp "$ARCHIVE" "${EXTRACT_DIR}/${BIN_NAME}"
		;;
esac

FOUND_BIN="$(find "$EXTRACT_DIR" -type f -name "$BIN_NAME" | head -n 1)"
if [ -z "$FOUND_BIN" ]; then
	echo "Could not locate binary '${BIN_NAME}' inside ${ASSET_NAME}" >&2
	exit 1
fi

mkdir -p "$DEST_DIR"
install -m 0755 "$FOUND_BIN" "$DEST_BIN"
echo "Installed ${BIN_NAME} (${TAG}) -> ${DEST_BIN}"
"$DEST_BIN" --version 2>/dev/null || "$DEST_BIN" -version 2>/dev/null || true
