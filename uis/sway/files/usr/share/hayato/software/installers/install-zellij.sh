#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64)
		RE='^zellij-aarch64-unknown-linux-gnu\.tar\.gz$'
		CS='^zellij-aarch64-unknown-linux-gnu\.sha256sum$'
		;;
	x86_64|amd64)
		RE='^zellij-x86_64-unknown-linux-gnu\.tar\.gz$'
		CS='^zellij-x86_64-unknown-linux-gnu\.sha256sum$'
		;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo zellij-org/zellij \
	--bin zellij \
	--asset-regex "$RE" \
	--checksum-regex "$CS" \
	"$@"
