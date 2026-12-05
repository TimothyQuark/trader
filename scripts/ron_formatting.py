"""Whitespace-only formatting for Trader's RON files."""

import argparse
import io
from pathlib import Path
import re
import stat
import sys
from tempfile import NamedTemporaryFile


OPENERS = {"(": ")", "[": "]", "{": "}"}
CLOSERS = set(OPENERS.values())
CODE_TOKEN = re.compile(r"""//|/\*|(?:br|r)(?P<hashes>#*)"|["'()\[\]{}]""")
COMMENT_TOKEN = re.compile(r"/\*|\*/")
QUOTED_TOKEN = {
    '"': re.compile(r'["\\]'),
    "'": re.compile(r"['\\]"),
}


def format_ron(source: str) -> str:
    """Indent existing lines without interpreting RON values or rewriting tokens."""
    formatted = []
    delimiters = []
    comment_depth = 0
    literal_end = None
    quoted = False
    newline = None

    for line_number, original in enumerate(io.StringIO(source, newline="\n"), 1):
        line = original.removesuffix("\n")
        ending = "\n" if original.endswith("\n") else ""
        if ending and line.endswith("\r"):
            line = line[:-1]
            ending = "\r\n"
        newline = newline or ending

        # A continuation line may begin with whitespace that belongs to a literal
        # or block comment, even if it ends with ordinary RON code.
        if not (literal_end or comment_depth):
            line = line.lstrip(" \t")
            depth = max(0, len(delimiters) - (line[:1] in CLOSERS))
            if line:
                line = "    " * depth + line

        offset = 0
        while offset < len(line):
            if literal_end:
                if quoted:
                    marker = QUOTED_TOKEN[literal_end].search(line, offset)
                    if marker is None:
                        break
                    if marker[0] == "\\":
                        offset = marker.end() + 1
                        continue
                    offset = marker.end()
                else:
                    end = line.find(literal_end, offset)
                    if end == -1:
                        break
                    offset = end + len(literal_end)
                literal_end = None
                continue

            if comment_depth:
                marker = COMMENT_TOKEN.search(line, offset)
                if marker is None:
                    break
                offset = marker.end()
                comment_depth += 1 if marker[0] == "/*" else -1
                continue

            marker = CODE_TOKEN.search(line, offset)
            if marker is None or marker[0] == "//":
                break
            token = marker[0]
            offset = marker.end()
            if token == "/*":
                comment_depth = 1
            elif marker["hashes"] is not None:
                literal_end = '"' + marker["hashes"]
                quoted = False
            elif token in QUOTED_TOKEN:
                literal_end = token
                quoted = True
            elif token in OPENERS:
                delimiters.append(OPENERS[token])
            elif not delimiters or token != delimiters.pop():
                raise ValueError(f"line {line_number}: unexpected closing delimiter {token!r}")

        if not (literal_end or comment_depth):
            line = line.rstrip(" \t")
        formatted.append(line + (ending or newline or "\n"))

    if literal_end:
        raise ValueError("unclosed string or character literal")
    if comment_depth:
        raise ValueError("unclosed block comment")
    if delimiters:
        raise ValueError(f"missing closing delimiter {delimiters[-1]!r}")
    return "".join(formatted)


def replace_file(path: Path, original: bytes, formatted: bytes) -> None:
    """Prepare the full replacement before changing the original path."""
    mode = stat.S_IMODE(path.stat().st_mode)
    temporary = NamedTemporaryFile(dir=path.parent, delete=False)
    replacement = Path(temporary.name)
    try:
        with temporary:
            temporary.write(formatted)
        replacement.chmod(mode)
        if path.read_bytes() != original:
            raise ValueError("file changed while formatting")
        replacement.replace(path)
    finally:
        replacement.unlink(missing_ok=True)


def run(*, check: bool) -> int:
    description = "Check RON formatting." if check else "Format a RON file in place."
    parser = argparse.ArgumentParser(description=description)
    parser.add_argument("path", type=Path, help="path to a UTF-8 RON file")
    path = parser.parse_args().path

    try:
        target = path.resolve(strict=True)
        if not target.is_file():
            raise ValueError("expected a regular file")
        original = target.read_bytes()
        source = original.decode("utf-8")
        formatted = format_ron(source)
        if formatted == source:
            return 0
        if check:
            source_lines = io.StringIO(source, newline="\n")
            formatted_lines = io.StringIO(formatted, newline="\n")
            for number, (before, after) in enumerate(zip(source_lines, formatted_lines), 1):
                if before != after:
                    line = before.removesuffix("\n").removesuffix("\r")
                    print(f"{path}:{number}: formatting needed: {line!r}", file=sys.stderr)
            return 1
        replace_file(target, original, formatted.encode("utf-8"))
    except (OSError, ValueError, RuntimeError) as error:
        print(f"{path}: {error}", file=sys.stderr)
        return 2
    return 0
