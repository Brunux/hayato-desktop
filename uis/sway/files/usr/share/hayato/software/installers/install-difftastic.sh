#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64) RE='^difft-.*-aarch64-unknown-linux-gnu\.tar\.gz$' ;;
	x86_64|amd64) RE='^difft-.*-x86_64-unknown-linux-gnu\.tar\.gz$' ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo Wilfred/difftastic \
	--bin difft \
	--asset-regex "$RE" \
	"$@"
