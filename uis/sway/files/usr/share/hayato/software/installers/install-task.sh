#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64) RE='^task_linux_arm64\.tar\.gz$' ;;
	x86_64|amd64) RE='^task_linux_amd64\.tar\.gz$' ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo go-task/task \
	--bin task \
	--asset-regex "$RE" \
	--checksum-regex 'checksums\.txt$' \
	"$@"
