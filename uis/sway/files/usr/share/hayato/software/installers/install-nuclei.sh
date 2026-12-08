#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64) RE='^nuclei_.*_linux_arm64\.zip$' ;;
	x86_64|amd64) RE='^nuclei_.*_linux_amd64\.zip$' ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo projectdiscovery/nuclei \
	--bin nuclei \
	--asset-regex "$RE" \
	--checksum-regex 'checksums\.txt$' \
	"$@"
