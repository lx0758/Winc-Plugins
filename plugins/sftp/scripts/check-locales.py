#!/usr/bin/env python3
"""Check that en-US and zh-CN locale files are complete and in sync."""

from __future__ import annotations

import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
# Proper nouns / brand words that may stay identical in Chinese.
SAME_ALLOWED = {"page.remote", "plugin.name", "remote.profile"}


def main() -> int:
    en = json.loads((ROOT / "locales/en-US.json").read_text(encoding="utf-8"))
    zh = json.loads((ROOT / "locales/zh-CN.json").read_text(encoding="utf-8"))
    errors: list[str] = []

    for name, table in (("en-US", en), ("zh-CN", zh)):
        for key, value in table.items():
            if not isinstance(value, str) or not value.strip():
                errors.append(f"{name}: empty or invalid value for {key}")

    for key in sorted(set(en) - set(zh)):
        errors.append(f"missing in zh-CN: {key}")
    for key in sorted(set(zh) - set(en)):
        errors.append(f"missing in en-US: {key}")

    manifest = (ROOT / "plugin.json").read_text(encoding="utf-8")
    referenced = set(re.findall(r"%([A-Za-z][\w.-]*)%", manifest))
    for source in sorted((ROOT / "src").rglob("*.rs")):
        text = source.read_text(encoding="utf-8")
        referenced.update(re.findall(r'\.tr\(\s*"([^"]+)"', text))
    for key in sorted(referenced):
        if key not in en:
            errors.append(f"missing in en-US: {key} (referenced)")
        if key not in zh:
            errors.append(f"missing in zh-CN: {key} (referenced)")

    for key in sorted(set(en) & set(zh)):
        if key not in SAME_ALLOWED:
            if en[key] == zh[key]:
                errors.append(f"untranslated: {key} is identical in both locales")
            if not re.search(r"[\u4e00-\u9fff]", zh[key]):
                errors.append(f"zh-CN has no Chinese text for {key}: {zh[key]!r}")

    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    print(f"locales OK: {len(en)} keys, en-US and zh-CN in sync")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
