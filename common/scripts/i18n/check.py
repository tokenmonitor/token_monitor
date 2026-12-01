#!/usr/bin/env python3
"""Checks every catalog against the template.

Fails on: a `{}` placeholder count that differs from the English text, a
translation containing a stray `%s`/`%d`, a `.po` that is not UTF-8, or
(with --complete) any untranslated message. Missing entries only warn, since
they fall back to English.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from lib import POT, catalog_path, extract, languages, parse_po  # noqa: E402


def main():
    complete = "--complete" in sys.argv
    found, bad = extract()
    ids = set(found)
    status = 0
    if bad:
        print("non-literal message ids:", *bad, sep="\n  ")
        status = 1
    if os.path.exists(POT):
        pot_ids = set(parse_po(POT)[0]) | set(parse_po(POT)[1])
        if pot_ids != ids:
            print("tokenmon-ui.pot is stale: run extract.py")
            status = 1
    for lang in languages():
        entries, fuzzy = parse_po(catalog_path(lang))
        problems = []
        for mid, msg in entries.items():
            if mid not in ids:
                problems.append(f"obsolete: {mid!r}")
            elif msg and msg.count("{}") != mid.count("{}"):
                problems.append(f"placeholders: {mid!r} -> {msg!r}")
            elif msg and ("%s" in msg or "%d" in msg) and "%s" not in mid and "%d" not in mid:
                problems.append(f"printf marker: {msg!r}")
        done = sum(1 for m in ids if entries.get(m))
        missing = len(ids) - done
        print(f"{lang}: {done}/{len(ids)} translated" + (f", {len(problems)} problems" if problems else ""))
        for p in problems[:10]:
            print("   " + p)
        if problems or fuzzy or (complete and missing):
            status = 1
    return status


if __name__ == "__main__":
    sys.exit(main())
