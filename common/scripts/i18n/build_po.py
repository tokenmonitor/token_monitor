#!/usr/bin/env python3
"""Builds common/i18n/<lang>/LC_MESSAGES/tokenmon-ui.po from numbered answers.

usage: build_po.py <lang> <answers.tsv>

Each answers line is `N<TAB>translation`, N as printed by numbered.py. `\\n`
in a translation is a newline. A line may be omitted to leave a message
untranslated (it then shows English). Prints problems and exits non-zero on
bad numbers or a changed `{}` placeholder count.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from lib import I18N, po_quote  # noqa: E402
from numbered import ids  # noqa: E402


def main():
    lang, tsv = sys.argv[1], sys.argv[2]
    msgids = ids()
    answers, errors = {}, []
    for ln, line in enumerate(open(tsv, encoding="utf-8"), 1):
        line = line.rstrip("\n")
        if not line.strip():
            continue
        num, _, text = line.partition("\t")
        if not num.strip().isdigit() or not 1 <= int(num) <= len(msgids):
            errors.append(f"line {ln}: bad number {num!r}")
            continue
        n = int(num)
        text = text.replace("\\n", "\n").strip()
        if not text:
            continue
        src = msgids[n - 1]
        if text.count("{}") != src.count("{}"):
            errors.append(f"{n}: placeholders differ: {src!r} -> {text!r}")
            continue
        answers[n] = text
    out = [
        'msgid ""', 'msgstr ""',
        '"Content-Type: text/plain; charset=UTF-8\\n"',
        f'"Language: {lang}\\n"', "",
    ]
    for n, mid in enumerate(msgids, 1):
        if n in answers:
            out += ["msgid " + po_quote(mid), "msgstr " + po_quote(answers[n]), ""]
    path = os.path.join(I18N, lang, "LC_MESSAGES", "tokenmon-ui.po")
    os.makedirs(os.path.dirname(path), exist_ok=True)
    open(path, "w", encoding="utf-8").write("\n".join(out))
    print(f"{lang}: {len(answers)}/{len(msgids)} written")
    for e in errors:
        print("  " + e)
    return 1 if errors else 0


if __name__ == "__main__":
    sys.exit(main())
