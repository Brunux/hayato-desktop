#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64) RE='^biome-linux-arm64$' ;;
	x86_64|amd64) RE='^biome-linux-x64$' ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo biomejs/biome \
	--bin biome \
	--asset-regex "$RE" \
	"$@"
