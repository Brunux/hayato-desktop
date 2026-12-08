#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64) RE='^cargo-binstall-aarch64-unknown-linux-gnu\.tgz$' ;;
	x86_64|amd64) RE='^cargo-binstall-x86_64-unknown-linux-gnu\.tgz$' ;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo cargo-bins/cargo-binstall \
	--bin cargo-binstall \
	--asset-regex "$RE" \
	"$@"
