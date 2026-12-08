#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64) RE='^bun-linux-aarch64\.zip$' ;;
	x86_64|amd64) RE='^bun-linux-x64\.zip$' ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo oven-sh/bun \
	--bin bun \
	--asset-regex "$RE" \
	--checksum-regex '^SHASUMS256\.txt$' \
	"$@"
