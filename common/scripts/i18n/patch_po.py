#!/usr/bin/env python3
"""Replaces translations in existing catalogs from `lang<TAB>N<TAB>text` lines.

usage: patch_po.py <patches.tsv>   (N as printed by numbered.py)
Rewrites each touched catalog completely from its parsed entries, so the
result stays well-formed. Placeholder counts are checked like build_po.py.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from lib import catalog_path, parse_po, po_quote  # noqa: E402
from numbered import ids  # noqa: E402


def main():
    msgids = ids()
    patches = {}
    bad = 0
    for ln, line in enumerate(open(sys.argv[1], encoding="utf-8"), 1):
        line = line.rstrip("\n")
        if not line.strip():
            continue
        parts = line.split("\t", 2)
        if len(parts) != 3 or not parts[1].isdigit() or not 1 <= int(parts[1]) <= len(msgids):
            print(f"line {ln}: malformed"); bad += 1; continue
        lang, n, text = parts[0], int(parts[1]), parts[2].replace("\\n", "\n").strip()
        src = msgids[n - 1]
        if text.count("{}") != src.count("{}"):
            print(f"{lang} {n}: placeholders differ: {text!r}"); bad += 1; continue
        patches.setdefault(lang, {})[src] = text
    for lang, upd in patches.items():
        path = catalog_path(lang)
        entries, _ = parse_po(path)
        entries.update(upd)
        out = ['msgid ""', 'msgstr ""', '"Content-Type: text/plain; charset=UTF-8\\n"',
               f'"Language: {lang}\\n"', ""]
        for mid in msgids:
            if entries.get(mid):
                out += ["msgid " + po_quote(mid), "msgstr " + po_quote(entries[mid]), ""]
        open(path, "w", encoding="utf-8").write("\n".join(out))
        print(f"{lang}: {len(upd)} patched")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
