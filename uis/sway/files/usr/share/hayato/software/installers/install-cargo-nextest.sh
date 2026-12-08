#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64)
		RE='^cargo-nextest-.*-aarch64-unknown-linux-gnu\.tar\.gz$'
		CS='^cargo-nextest-.*-aarch64-unknown-linux-gnu\.sha256$'
		;;
	x86_64|amd64)
		RE='^cargo-nextest-.*-x86_64-unknown-linux-gnu\.tar\.gz$'
		CS='^cargo-nextest-.*-x86_64-unknown-linux-gnu\.sha256$'
		;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo nextest-rs/nextest \
	--bin cargo-nextest \
	--asset-regex "$RE" \
	--checksum-regex "$CS" \
	"$@"
