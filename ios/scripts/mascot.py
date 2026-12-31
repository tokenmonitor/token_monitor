#!/usr/bin/env python3
"""Draws the TokenMon character in its own colors from the shared one-color mark.

The mark's first path holds the outline of the body and then the face window;
the other two are the eyes. The dark variant adds a soft white line outside the
body, so the character stays apart from a dark background.

With "asleep" the eyes are closed.

usage: mascot.py <tokenmon-mark.svg> <imageset folder> <width in points> [asleep]
"""
import json
import pathlib
import re
import sys

BODY, FACE, EYE = "#2b2d3a", "#ffffff", "#252733"
# The mark draws in tenths of a pixel with the y axis up.
SCALE, SIZE = 0.1, 1024
LINE_POINTS, LINE_OPACITY = 1.5, 0.6
# Closed eyes, in pixels, where the open ones are.
CLOSED = (f'<path d="M384 494Q421 532 458 494M573 494Q610 532 647 494" fill="none" '
          f'stroke="{EYE}" stroke-width="16" stroke-linecap="round"/>')


def numbers(text):
    return [int(n) for n in re.findall(r"-?\d+", text)]


def body_and_face(path):
    """Splits the first path in two, with both starting at absolute points."""
    body, rest = path.split("z", 1)
    x, y = numbers(body)[:2]
    move = re.match(r"\s*m\s*(-?\d+)\s+(-?\d+)\s*", rest)
    face = f"M{x + int(move[1])} {y + int(move[2])} {rest[move.end():]}"
    return body + "z", face


def bounds(body):
    """The box around the body's points, control points included, in pixels."""
    xs, ys, x, y = [], [], 0, 0
    for command, args in re.findall(r"([Mmcl])([^Mmclz]*)", body):
        values = numbers(args)
        step = 6 if command == "c" else 2
        for start in range(0, len(values), step):
            group = values[start:start + step]
            points = list(zip(group[::2], group[1::2]))
            if command != "M":
                points = [(x + dx, y + dy) for dx, dy in points]
            xs += [px for px, _ in points]
            ys += [py for _, py in points]
            x, y = points[-1]
    return min(xs) * SCALE, SIZE - max(ys) * SCALE, max(xs) * SCALE, SIZE - min(ys) * SCALE


def drawing(paths, width, outlined, asleep):
    body, face = body_and_face(paths[0])
    left, top, right, bottom = bounds(body)
    # Room for the line, the same in both variants so that they line up.
    margin = (right - left) * 2 * LINE_POINTS / width
    box = (left - margin, top - margin, right - left + 2 * margin, bottom - top + 2 * margin)
    line = ""
    if outlined:
        # Twice the width, under the body: only the outer half shows.
        stroke = 2 * LINE_POINTS * box[2] / width / SCALE
        line = (f'<path d="{body}" fill="none" stroke="{FACE}" '
                f'stroke-opacity="{LINE_OPACITY}" stroke-width="{stroke:.0f}"/>')
    eyes = "".join(f'<path d="{eye}" fill="{EYE}"/>' for eye in paths[1:])
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" '
        f'height="{width * box[3] / box[2]:.2f}" '
        f'viewBox="{" ".join(f"{v:.2f}" for v in box)}">'
        f'<g transform="translate(0,{SIZE}) scale({SCALE},-{SCALE})">{line}'
        f'<path d="{body}" fill="{BODY}"/><path d="{face}" fill="{FACE}"/>'
        f'{"" if asleep else eyes}</g>{CLOSED if asleep else ""}</svg>\n'
    )


def main(mark, folder, width, asleep=False):
    paths = [
        " ".join(d.split())
        for d in re.findall(r'<path d="(.*?)"/>', pathlib.Path(mark).read_text(), re.S)
    ]
    if len(paths) != 3:
        sys.exit(f"{mark}: expected the body and two eyes, found {len(paths)} paths")
    folder = pathlib.Path(folder)
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "light.svg").write_text(drawing(paths, width, outlined=False, asleep=asleep))
    (folder / "dark.svg").write_text(drawing(paths, width, outlined=True, asleep=asleep))
    contents = {
        "images": [
            {"filename": "light.svg", "idiom": "universal"},
            {
                "filename": "dark.svg",
                "idiom": "universal",
                "appearances": [{"appearance": "luminosity", "value": "dark"}],
            },
        ],
        "info": {"author": "xcode", "version": 1},
        "properties": {"preserves-vector-representation": True},
    }
    (folder / "Contents.json").write_text(json.dumps(contents) + "\n")


if __name__ == "__main__":
    main(sys.argv[1], sys.argv[2], int(sys.argv[3]), sys.argv[4:] == ["asleep"])
