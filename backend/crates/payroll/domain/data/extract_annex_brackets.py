# SPDX-License-Identifier: LicenseRef-Proprietary
"""Rebuild Annex 2 from the six PDFs in SOURCES (pass local paths in that order).

Download each file from https://www.law.go.kr/LSW/flDownload.do?bylClsCd=110201&flSeq=FILE_ID
with its official file identifier. The February 27 and March 1 decree views both
link file 163131205. The amendment applies to withholding from March 1.
"""
import hashlib
from pathlib import Path
import re
import sys

import pymupdf


SOURCES = [
    ("Jan 1", 163145919, "9c4adba1e64371710c90baf38d70ece822d2a9d9519288c9d0587259ac503c9f"),
    ("Jan 2", 163149325, "feec4b6f3bff535b779d854e3a7b9dfe7ad90b279932f3951a4ca92c09b4716f"),
    ("Feb 27 / Mar 1", 163131205, "95cb92cceb896b183e44613811c52637c9f8405123b03cd54e2e37c17d4301d4"),
    ("Apr 23", 163683679, "1d013845a0b953e401aaef7b83c04ff797a749e4b1c3df0c27cd9cac67417d8a"),
    ("Jul 1", 164391983, "c8eb001318c7ba68546c7067cabe8681b3bec4851c54cb101e049628db51e4ac"),
    ("Oct 1", 169813489, "c1b533d6d3bbbcf51d8c6a57a453c17764c6fc81bcdeb5d62ea9ba1f2690f628"),
]


def read_annex(path, child_credits):
    doc = pymupdf.open(path)
    note = doc[0].get_text()
    assert all(credit in note for credit in child_credits)
    grid = []
    for page in doc:
        lines = {}
        for x, y, _, _, word, *_ in page.get_text("words"):
            lines.setdefault(round(y), []).append((x, word))
        for _, words in sorted(lines.items()):
            cells = [word for _, word in sorted(words)]
            if len(cells) == 12 and cells[0].startswith("10,000") and not cells[0].isascii():
                cells = ["10,000", "10,001", *cells[1:]]
            if len(cells) == 13 and all(re.fullmatch(r"[\d,]+|-", cell) for cell in cells):
                grid.append([int(c.replace(",", "")) if c != "-" else 0 for c in cells])
    assert len(grid) == 647 and grid[0][0] == 770 and grid[-1][0] == 10_000
    assert all(a[1] == b[0] for a, b in zip(grid, grid[1:]))
    assert all(row[-2] >= row[-1] for row in grid)
    return grid


def main(paths):
    assert len(paths) == len(SOURCES)
    grids = []
    for index, (path, (label, _, digest)) in enumerate(zip(paths, SOURCES)):
        assert hashlib.sha256(Path(path).read_bytes()).hexdigest() == digest, label
        credits = ("12,500", "29,160", "25,000") if index < 2 else ("20,830", "45,830", "33,330")
        grids.append(read_annex(path, credits))
    assert all(grid == grids[0] for grid in grids)
    target = Path(__file__).with_name("annex_brackets_2026.in")
    rows = [", ".join(map(str, (row[0], *row[2:]))) for row in grids[0]]
    target.write_text("[\n" + "".join(f"    [{row}],\n" for row in rows) + "]\n")


if __name__ == "__main__":
    main(sys.argv[1:])
