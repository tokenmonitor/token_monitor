#!/usr/bin/env python3
"""Rewrites common/i18n/tokenmon-ui.pot from every @tr / tr! / tr_noop! literal.

Exits non-zero when a call passes something other than a string literal, since
the extractor could not see that message.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from lib import POT, extract, po_quote  # noqa: E402


def main():
    found, bad = extract()
    lines = [
        'msgid ""', 'msgstr ""',
        '"Project-Id-Version: TokenMon\\n"',
        '"Content-Type: text/plain; charset=UTF-8\\n"', '',
    ]
    for msgid in sorted(found):
        refs = sorted(set(found[msgid]))
        lines.append("#: " + " ".join(refs[:4]))
        lines.append("msgid " + po_quote(msgid))
        lines.append('msgstr ""')
        lines.append("")
    with open(POT, "w", encoding="utf-8") as f:
        f.write("\n".join(lines))
    print(f"{len(found)} messages -> {os.path.relpath(POT)}")
    if bad:
        print("non-literal message ids (the extractor cannot read these):")
        for b in bad:
            print("  " + b)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
