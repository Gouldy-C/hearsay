#!/usr/bin/env bash
# Build the Linux downloads inside an Ubuntu 24.04 container, from any OS with
# Docker (Windows: run from Git Bash or WSL). Output goes to dist/.
set -euo pipefail
cd "$(dirname "$0")/.."
docker build -f packaging/linux/Dockerfile -t hearsay-build .
mkdir -p dist
# Git Bash needs a Windows-style path for the volume mount.
out="$(pwd -W 2>/dev/null || pwd)/dist"
docker run --rm -v "$out:/out" hearsay-build
ls -l dist
