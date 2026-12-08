#!/usr/bin/env bash
set -euo pipefail
DIR="$(cd "$(dirname "$0")" && pwd)"
ARCH="$(uname -m)"
case "$ARCH" in
	aarch64|arm64)
		RE='^deno-aarch64-unknown-linux-gnu\.zip$'
		CS='^deno-aarch64-unknown-linux-gnu\.zip\.sha256sum$'
		;;
	x86_64|amd64)
		RE='^deno-x86_64-unknown-linux-gnu\.zip$'
		CS='^deno-x86_64-unknown-linux-gnu\.zip\.sha256sum$'
		;;
	*) echo "Unsupported architecture: $ARCH" >&2; exit 1 ;;
esac
exec bash "$DIR/github-release-tool.sh" \
	--repo denoland/deno \
	--bin deno \
	--asset-regex "$RE" \
	--checksum-regex "$CS" \
	"$@"
