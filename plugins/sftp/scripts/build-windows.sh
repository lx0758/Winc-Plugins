#!/usr/bin/env bash
set -euo pipefail

# Cross-compile the Windows x64 binary from Linux/macOS using zig as the C
# cross compiler/linker (no mingw or root required).
# Requirements:
#   - rustup target add x86_64-pc-windows-gnu
#   - cargo install cargo-zigbuild
#   - zig in PATH (https://ziglang.org/download/)
cd "$(dirname "$0")/.."

cargo zigbuild --release --target x86_64-pc-windows-gnu

mkdir -p .winc-bin
cp target/x86_64-pc-windows-gnu/release/winc-sftp.exe .winc-bin/winc-sftp.exe
echo "Built .winc-bin/winc-sftp.exe"
