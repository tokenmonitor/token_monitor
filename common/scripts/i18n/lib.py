"""Shared helpers for the i18n tools: finding messages and reading catalogs."""
import os
import re
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), "..", "..", ".."))
I18N = os.path.join(ROOT, "common", "i18n")
POT = os.path.join(I18N, "tokenmon-ui.pot")
SKIP_DIRS = {"target", ".git", ".claude", "node_modules", "swift"}
# Rust macros/functions and Slint's @tr that take a message id literal first.
CALL = re.compile(r'(@tr|\btr_noop!|\btr!|\btr_args|\bi18n::tr)\s*\(\s*')


def source_files():
    for base in ("common", "windows", "macos/rust"):
        for d, dirs, files in os.walk(os.path.join(ROOT, base)):
            dirs[:] = [x for x in dirs if x not in SKIP_DIRS]
            for f in files:
                if f.endswith((".rs", ".slint")):
                    yield os.path.join(d, f)


def read_literal(s, i):
    """Parses a quoted literal at s[i]; returns (text, next index) or None."""
    if i >= len(s) or s[i] != '"':
        return None
    i += 1
    out = []
    while i < len(s):
        c = s[i]
        if c == '"':
            return "".join(out), i + 1
        if c == "\\":
            n = s[i + 1]
            if n == "n":
                out.append("\n"); i += 2
            elif n == "t":
                out.append("\t"); i += 2
            elif n in '"\\':
                out.append(n); i += 2
            elif n == "u":
                m = re.match(r"\{([0-9a-fA-F]+)\}", s[i + 2:])
                out.append(chr(int(m.group(1), 16))); i += 2 + m.end()
            elif n == "\n":  # Rust line continuation: skip the indent
                i += 2
                while i < len(s) and s[i] in " \t\n":
                    i += 1
            else:
                out.append(n); i += 2
        else:
            out.append(c); i += 1
    return None


def extract():
    """Returns ({msgid: [refs]}, [non-literal call sites])."""
    found, bad = {}, []
    for path in source_files():
        text = open(path, encoding="utf-8").read()
        rel = os.path.relpath(path, ROOT)
        for m in CALL.finditer(text):
            lit = read_literal(text, m.end())
            line = text.count("\n", 0, m.start()) + 1
            if lit is None:
                # Runtime lookups of ids marked elsewhere with tr_noop! are fine.
                if m.group(1) in ("@tr", "tr_noop!", "tr!"):
                    bad.append(f"{rel}:{line}")
                continue
            if lit[0] and lit[0] != "...":
                found.setdefault(lit[0], []).append(f"{rel}:{line}")
    return found, bad


def po_quote(s):
    return '"' + s.replace("\\", "\\\\").replace('"', '\\"').replace("\n", "\\n").replace("\t", "\\t") + '"'


def parse_po(path):
    """{msgid: msgstr} of non-fuzzy entries, plus the set of fuzzy ids."""
    entries, fuzzy_ids = {}, set()
    cur_id = cur_str = None
    fuzzy = False
    field = None

    def flush():
        nonlocal cur_id, cur_str, fuzzy
        if cur_id is None:
            return
        if cur_id:
            if fuzzy:
                fuzzy_ids.add(cur_id)
            else:
                entries[cur_id] = cur_str or ""
        cur_id = cur_str = None
        fuzzy = False

    def unq(r):
        r = r.strip()
        lit = read_literal(r, 0)
        return lit[0] if lit else ""

    for line in open(path, encoding="utf-8"):
        line = line.strip()
        if not line:
            flush(); field = None
        elif line.startswith("#,"):
            fuzzy = fuzzy or "fuzzy" in line
        elif line.startswith("#"):
            pass
        elif line.startswith("msgid"):
            flush()
            cur_id = unq(line[5:]); field = "id"
        elif line.startswith("msgstr"):
            cur_str = unq(line[6:]); field = "str"
        elif line.startswith('"'):
            if field == "id":
                cur_id += unq(line)
            elif field == "str":
                cur_str += unq(line)
    flush()
    return entries, fuzzy_ids


def languages():
    return sorted(
        d for d in os.listdir(I18N)
        if os.path.isfile(os.path.join(I18N, d, "LC_MESSAGES", "tokenmon-ui.po"))
    )


def catalog_path(lang):
    return os.path.join(I18N, lang, "LC_MESSAGES", "tokenmon-ui.po")
