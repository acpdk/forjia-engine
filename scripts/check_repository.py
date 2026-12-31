#!/usr/bin/env python3
"""Fails when a tracked file breaks a rule of docs/FOUNDATIONS.md that needs no compiler.

- No merge conflict marker is left.
- No character is invisible or shows the text in another order than the compiler reads it.
- No code file has more than MAX_LINES lines.
- Every guarantee names a test that exists, even an ignored one, and every debt row that a document
  or the Rust code names exists. A file of `docs/debt/` holds one row and is named after its id.
- Every link of a document to a file or a heading of this repository leads somewhere, and the manual,
  `README.md`, names every crate.
- Every file with no BINARY extension is UTF-8, so that these rules reach it.
"""

import itertools
import posixpath
import re
import subprocess
import sys
from pathlib import Path, PurePosixPath

ROOT = Path(__file__).resolve().parents[1]
MAX_LINES = 1500
CODE = {".rs", ".wgsl", ".py", ".sh", ".mjs"}
BINARY = {".flac", ".glb", ".jpg", ".png"}
MARKER = re.compile(r"(<{7}|\|{7}|>{7}) ")
HIDDEN = re.compile(
    "[\x00-\x08\x0b-\x1f\x7f-\x9f\xad\u034f\u0600-\u0605\u061c\u06dd\u070f\u0890\u0891\u08e2"
    "\u115f\u1160\u17b4\u17b5\u180b-\u180f\u200b-\u200f\u2028-\u202e\u2060-\u206f\u2800\u3164"
    "\ufe00-\ufe0f\ufeff\uffa0\ufff0-\ufffb\U000110bd\U000110cd\U00013430-\U0001343f"
    "\U0001bca0-\U0001bca3\U0001d173-\U0001d17a\U000e0000-\U000e0fff]"
)
TEST = re.compile(r"#\[test\]\s*(?:(?:#\[[^\]]*\]|//[^\n]*)\s*)*fn (\w+)\(")
DEBT = re.compile(r"\bE\d{1,3}\b")
DEBT_FILE = re.compile(r"docs/debt/(E\d{1,3})\.md")

FENCE = re.compile(r"^ *```.*?^ *```", re.DOTALL | re.MULTILINE)
CODE_SPAN = re.compile(r"`[^`\n]+`")
LINK = re.compile(r"\]\(([^)\s]+)\)")
HEADING = re.compile(r"^#+ +(.+?) *$", re.MULTILINE)
CRATE = re.compile(r"(crates/[^/]+)/Cargo\.toml")


def text_problems(path, text):
    """Conflict markers and hidden characters of one file, and its length if it is code."""
    found = []
    lines = text.split("\n")
    for number, line in enumerate(lines, 1):
        line = line.removesuffix("\r")
        if MARKER.match(line):
            found.append(f"{path}:{number}: merge conflict marker")
        for character in HIDDEN.findall(line):
            found.append(f"{path}:{number}: hidden character U+{ord(character):04X}")
    length = len(text.splitlines())
    if Path(path).suffix in CODE and length > MAX_LINES:
        found.append(f"{path}: {length} lines, over the limit of {MAX_LINES}; split it")
    return found


def rows(document):
    """The cells of each row of the first Markdown table of a document, without its heading."""
    lines = [line.strip() for line in document.splitlines()]
    start = next((index for index, line in enumerate(lines) if line.startswith("|")), len(lines))
    table = list(itertools.takewhile(bool, lines[start:]))[2:]
    cells = [re.split(r"(?<!\\)\|", line.removeprefix("|").removesuffix("|")) for line in table]
    return [[cell.strip() for cell in row] for row in cells]


def register(texts, name):
    """The documents of a register, by path: `docs/<name>.md` and each file of `docs/<name>/`."""
    return {path: text for path, text in texts.items()
            if path == f"docs/{name}.md" or path.startswith(f"docs/{name}/")}


def guarantee_problems(documents, tests):
    """Guarantees without a test, and names that are neither one of `tests`, by file, nor a CI job."""
    if "docs/guarantees.md" not in documents:
        return ["docs/guarantees.md: it is missing"]
    return [problem for path, text in documents.items() for problem in table_problems(path, text, tests)]


def table_problems(path, guarantees, tests):
    """The guarantee problems of one document."""
    found = []
    known = set(tests).union(*tests.values())
    table = rows(guarantees)
    if not table:
        found.append(f"{path}: it has no table of guarantees")
    if sum(line.strip().startswith("|") for line in guarantees.splitlines()) > len(table) + 2:
        found.append(f"{path}: only its first table is checked; join the others to it")
    for cells in table:
        named = re.findall(r"`([^`]+)`", cells[1]) if len(cells) == 2 else []
        named = [name for name in named if not name.startswith("ci-")]
        found += [f"{path}: `{name}` is no test" for name in named if name not in known]
        if not named:
            found.append(f"{path}: no test for: {cells[0]}")
    return found


def debt_problems(documents, debt):
    """Debt rows that a document names and `debt` lacks, rows with the same id, and misnamed files."""
    named = {path: [cells[0] for cells in rows(text)] for path, text in debt.items()}
    ids = [row for found in named.values() for row in found]
    found = [f"docs/debt: {row} is there twice" for row in sorted(set(ids)) if ids.count(row) > 1]
    for path, inside in named.items():
        name = DEBT_FILE.fullmatch(path)
        if path != "docs/debt.md" and (not name or inside != [name[1]]):
            found.append(f"{path}: a file here holds one row and is named after its id, as in E141.md")
    for path, text in documents.items():
        missing = sorted(set(DEBT.findall(text)) - set(ids))
        found += [f"{path}: {row} is not in docs/debt.md or docs/debt/" for row in missing]
    return found


def anchors(document):
    """What a link writes after `#` for each heading of a document, as GitHub makes it."""
    found = []
    for heading in HEADING.findall(FENCE.sub("", document)):
        text = re.sub(r"\]\([^)]*\)", "]", heading).lower()
        name = re.sub(r"[^\w\- ]", "", text).replace(" ", "-")
        repeated = sum(re.fullmatch(re.escape(name) + r"(-\d+)?", other) is not None for other in found)
        found.append(f"{name}-{repeated}" if repeated else name)
    return set(found)


def link_problems(documents, paths):
    """Links of the documents, by path, to a file that is not one of `paths` or to a missing heading."""
    known = set(paths).union(str(parent) for path in paths for parent in PurePosixPath(path).parents)
    found = []
    for path, text in documents.items():
        for link in LINK.findall(CODE_SPAN.sub("", FENCE.sub("", text))):
            if re.match(r"[a-z]+:", link):
                continue
            file, _, heading = link.partition("#")
            target = posixpath.normpath(posixpath.join(posixpath.dirname(path), file)) if file else path
            missing_heading = heading and target in documents and heading not in anchors(documents[target])
            if target not in known or missing_heading:
                found.append(f"{path}: the link `{link}` leads nowhere")
    return found


def crate_problems(manual, paths):
    """Crates that the manual does not name."""
    crates = [crate[1] for path in paths if (crate := CRATE.fullmatch(path))]
    return [f"README.md: `{crate}` is not in it" for crate in crates if f"`{crate}`" not in manual]


def tracked_paths():
    """The path of every tracked file."""
    listed = subprocess.run(["git", "ls-files", "-z"], cwd=ROOT, capture_output=True, check=True)
    return [path for path in listed.stdout.decode().split("\0") if (ROOT / path).is_file()]


def main():
    paths = tracked_paths()
    files = {path: (ROOT / path).read_bytes() for path in paths if Path(path).suffix not in BINARY}
    texts = {path: data.decode(errors="replace") for path, data in files.items()}
    found = [f"{path}: it is not UTF-8" for path in files if texts[path].encode() != files[path]]
    found += [problem for path, text in texts.items() for problem in text_problems(path, text)]
    code = {path: text for path, text in texts.items() if path.endswith(".rs")}
    tests = {path: names for path, text in code.items() if (names := TEST.findall(text))}
    found += guarantee_problems(register(texts, "guarantees"), tests)
    documents = {path: text for path, text in texts.items() if path.endswith((".md", ".rs"))}
    found += debt_problems(documents, register(texts, "debt"))
    found += link_problems({path: text for path, text in texts.items() if path.endswith(".md")}, paths)
    found += crate_problems(texts.get("README.md", ""), paths)
    print("\n".join(found) or f"repository: {len(texts)} files, {sum(map(len, tests.values()))} tests, no problem")
    return 1 if found else 0


if __name__ == "__main__":
    sys.exit(main())
