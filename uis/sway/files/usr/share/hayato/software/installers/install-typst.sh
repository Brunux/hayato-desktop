#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64) RE='^typst-aarch64-unknown-linux-musl\.tar\.xz$' ;;
	x86_64|amd64) RE='^typst-x86_64-unknown-linux-musl\.tar\.xz$' ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo typst/typst \
	--bin typst \
	--asset-regex "$RE" \
	"$@"
