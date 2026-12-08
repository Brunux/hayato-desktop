#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64) RE='^gitleaks_.*_linux_arm64\.tar\.gz$' ;;
	x86_64|amd64) RE='^gitleaks_.*_linux_x64\.tar\.gz$' ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo gitleaks/gitleaks \
	--bin gitleaks \
	--asset-regex "$RE" \
	--checksum-regex 'checksums\.txt$' \
	"$@"
