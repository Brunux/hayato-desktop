#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64) RE='^aarch64-linux-feroxbuster\.tar\.gz$' ;;
	x86_64|amd64) RE='^x86_64-linux-feroxbuster\.tar\.gz$' ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo epi052/feroxbuster \
	--bin feroxbuster \
	--asset-regex "$RE" \
	"$@"
