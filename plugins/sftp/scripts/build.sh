#!/usr/bin/env bash
set -euo pipefail

# Build the plugin binary and place it where Winc expects it for development
# ("Load development plugin").
cd "$(dirname "$0")/.."

cargo build --release

mkdir -p .winc-bin
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*|Windows_NT)
    cp target/release/winc-sftp.exe .winc-bin/winc-sftp.exe
    echo "Built .winc-bin/winc-sftp.exe"
    ;;
  *)
    cp target/release/winc-sftp .winc-bin/winc-sftp
    echo "Built .winc-bin/winc-sftp"
    ;;
esac
