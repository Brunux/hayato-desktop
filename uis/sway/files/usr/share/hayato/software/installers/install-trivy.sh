#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64) RE='^trivy_.*_Linux-ARM64\.tar\.gz$' ;;
	x86_64|amd64) RE='^trivy_.*_Linux-64bit\.tar\.gz$' ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo aquasecurity/trivy \
	--bin trivy \
	--asset-regex "$RE" \
	--checksum-regex 'checksums\.txt$' \
	"$@"
