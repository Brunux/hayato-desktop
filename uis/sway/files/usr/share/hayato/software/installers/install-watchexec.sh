#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64) RE='^watchexec-.*-aarch64-unknown-linux-gnu\.tar\.xz$' ;;
	x86_64|amd64) RE='^watchexec-.*-x86_64-unknown-linux-gnu\.tar\.xz$' ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo watchexec/watchexec \
	--bin watchexec \
	--asset-regex "$RE" \
	--checksum-regex '^SHA256SUMS$' \
	"$@"
