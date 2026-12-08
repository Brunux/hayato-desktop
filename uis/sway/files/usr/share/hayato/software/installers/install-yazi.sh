#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64) RE='^yazi-aarch64-unknown-linux-gnu\.zip$' ;;
	x86_64|amd64) RE='^yazi-x86_64-unknown-linux-gnu\.zip$' ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo sxyazi/yazi \
	--bin yazi \
	--asset-regex "$RE" \
	"$@"
