#!/usr/bin/env python3
"""Update main.binaries in plugin.json from packaged release ZIP archives.

Usage:
  python3 scripts/update-binaries.py --tag v0.1.0 --dir release \
      --repo lx0758/Winc-Plugins
"""

from __future__ import annotations

import argparse
import hashlib
import json
from pathlib import Path

ASSETS = [
    ("macos-arm64", "sftp-macos-arm64.zip"),
    ("macos-x64", "sftp-macos-x64.zip"),
    ("linux-arm64", "sftp-linux-arm64.zip"),
    ("linux-x64", "sftp-linux-x64.zip"),
    ("windows-arm64", "sftp-windows-arm64.zip"),
    ("windows-x64", "sftp-windows-x64.zip"),
]


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--tag", required=True, help="release tag, e.g. v0.1.0")
    parser.add_argument("--dir", required=True, help="directory containing the release ZIPs")
    parser.add_argument("--repo", default="lx0758/Winc-Plugins", help="GitHub owner/repo")
    parser.add_argument(
        "--manifest",
        default=str(Path(__file__).resolve().parent.parent / "plugin.json"),
        help="path to plugin.json",
    )
    args = parser.parse_args()

    release_dir = Path(args.dir)
    manifest_path = Path(args.manifest)
    manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    main_section = manifest.setdefault("main", {})

    binaries = {}
    for key, asset in ASSETS:
        path = release_dir / asset
        if not path.is_file():
            raise SystemExit(f"missing release archive: {path}")
        data = path.read_bytes()
        binaries[key] = {
            "url": f"https://github.com/{args.repo}/releases/download/{args.tag}/{asset}",
            "sha256": hashlib.sha256(data).hexdigest(),
            "size": len(data),
        }

    main_section["binaries"] = binaries
    manifest_path.write_text(
        json.dumps(manifest, ensure_ascii=False, indent=2) + "\n",
        encoding="utf-8",
    )
    print(f"updated {manifest_path} with {len(binaries)} platform binaries")


if __name__ == "__main__":
    main()
