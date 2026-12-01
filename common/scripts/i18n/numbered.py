#!/usr/bin/env python3
"""Prints the template's messages as `N<TAB>english`, N counting from 1.

Translators answer with the same numbers (`build_po.py`), so no English text
has to be copied back and mistyped.
"""
import os
import sys

sys.path.insert(0, os.path.dirname(__file__))
from lib import POT, parse_po  # noqa: E402


def ids():
    # parse_po drops empty msgstr entries as ids are keys with "" values.
    return sorted(parse_po(POT)[0])


if __name__ == "__main__":
    for i, mid in enumerate(ids(), 1):
        print(f"{i}\t{mid.replace(chr(10), '\\n')}")
