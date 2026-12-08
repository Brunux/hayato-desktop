#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64) RE='^k9s_Linux_arm64\.tar\.gz$' ;;
	x86_64|amd64) RE='^k9s_Linux_amd64\.tar\.gz$' ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo derailed/k9s \
	--bin k9s \
	--asset-regex "$RE" \
	--checksum-regex '^checksums\.sha256$' \
	"$@"
