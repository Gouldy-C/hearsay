#!/usr/bin/env bash
# Build the Linux downloads, on Linux (Ubuntu, WSL, or CI):
#   dist/hearsay-<version>-linux-x64.tar.gz   portable: unpack, run ./install.sh
#   dist/hearsay_<version>-1_amd64.deb        if cargo-deb is installed
#
# Build on the oldest Ubuntu you want to support (24.04): the binaries then run
# on newer releases too. Needs: build-essential pkg-config libasound2-dev, Rust.
# No Linux machine? Use scripts/dist-linux-docker.sh instead.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version *= *"\(.*\)"/\1/p' Cargo.toml | head -1)
arch=$(uname -m)
case "$arch" in x86_64) arch=x64 ;; aarch64) arch=arm64 ;; esac
name="hearsay-$version-linux-$arch"
stage="dist/$name"

echo "Building Hearsay $version for Linux ($arch)..."
cargo build --release --locked
cargo test --release --locked

rm -rf "$stage"
mkdir -p "$stage"
cp target/release/hearsay target/release/hearsayw README.md LICENSE "$stage/"
cat > "$stage/install.sh" <<'EOF'
#!/bin/sh
# Installs Hearsay for this user: ~/.local/bin, app menu, GNOME shortcuts,
# start at login, and the voice download (~350 MB, once).
cd "$(dirname "$0")" && exec ./hearsay install
EOF
chmod +x "$stage/install.sh" "$stage/hearsay" "$stage/hearsayw"

tar -C dist -czf "dist/$name.tar.gz" "$name"
(cd dist && sha256sum "$name.tar.gz" > "$name.tar.gz.sha256")
echo "Built dist/$name.tar.gz"

if cargo deb --version >/dev/null 2>&1; then
    cargo deb --no-build --no-strip --output dist/
    for f in dist/*.deb; do (cd dist && sha256sum "$(basename "$f")" > "$(basename "$f").sha256"); done
    echo "Built $(ls dist/*.deb)"
else
    echo "(cargo-deb not installed; skipping .deb — 'cargo install cargo-deb' to enable)"
fi
