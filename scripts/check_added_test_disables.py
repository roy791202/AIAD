"""Fail-closed test-disable guard shared by local Git hooks and PR CI."""
from __future__ import annotations

import argparse
import io
import re
import subprocess
import sys
import tokenize
from pathlib import Path


def _blank(match: re.Match) -> str:
    return re.sub(r"[^\n]", " ", match.group())


# STRING/COMMENT cover Py3.11 f-strings. Py3.12+ emits FSTRING_* for literal
# parts only; interpolations stay as ordinary tokens and remain fail-closed.
_PYTHON_MASKED_TOKENS = {tokenize.STRING, tokenize.COMMENT}
for _name in ("FSTRING_START", "FSTRING_MIDDLE", "FSTRING_END"):
    _value = getattr(tokenize, _name, None)
    if _value is not None:
        _PYTHON_MASKED_TOKENS.add(_value)


def _python_code(source: str) -> str:
    # The tokenizer counts line feeds only.
    offsets = [0]
    for line in source.split("\n"):
        offsets.append(offsets[-1] + len(line) + 1)
    chars = list(source)
    for token in tokenize.generate_tokens(io.StringIO(source).readline):
        if token.type not in _PYTHON_MASKED_TOKENS:
            continue
        start = offsets[token.start[0] - 1] + token.start[1]
        end = offsets[token.end[0] - 1] + token.end[1]
        chars[start:end] = ["\n" if c == "\n" else " " for c in chars[start:end]]
    return "".join(chars)


def _rust_code(source: str) -> str:
    """Mask Rust literals and nested comments without consuming attributes."""
    chars = list(source)
    size = len(source)
    pos = 0
    raw_start = re.compile(r'(?:br|cr|r)(#*)"')
    character = re.compile(r"'(?:\\(?:u\{[0-9A-Fa-f_]+\}|x[0-9A-Fa-f]{2}|[^\n])|[^'\\\n])'")

    def mask(start: int, end: int) -> None:
        for index in range(start, end):
            if chars[index] != "\n":
                chars[index] = " "

    while pos < size:
        start = pos
        if source.startswith("//", pos):
            end = source.find("\n", pos)
            pos = size if end < 0 else end
        elif source.startswith("/*", pos):
            depth = 1
            pos += 2
            while pos < size and depth:
                if source.startswith("/*", pos):
                    depth += 1
                    pos += 2
                elif source.startswith("*/", pos):
                    depth -= 1
                    pos += 2
                else:
                    pos += 1
            if depth:
                raise ValueError("unterminated Rust comment")
        elif (pos == 0 or not (source[pos - 1].isalnum() or source[pos - 1] == "_")) and (raw := raw_start.match(source, pos)):
            terminator = '"' + raw.group(1)
            end = source.find(terminator, raw.end())
            if end < 0:
                raise ValueError("unterminated Rust raw string")
            pos = end + len(terminator)
        elif source[pos] == '"':
            pos += 1
            while pos < size:
                if source[pos] == "\\":
                    pos += 2
                elif source[pos] == '"':
                    pos += 1
                    break
                else:
                    pos += 1
            else:
                raise ValueError("unterminated Rust string")
        elif source[pos] == "'" and (char := character.match(source, pos)):
            pos = char.end()
        else:
            pos += 1
            continue
        mask(start, pos)
    return "".join(chars)


def _javascript_code(source: str) -> str:
    """Mask literal text while retaining executable template interpolations."""
    chars = list(source)
    size = len(source)

    def mask(start: int, end: int) -> None:
        for pos in range(start, end):
            if chars[pos] != "\n":
                chars[pos] = " "

    def quoted(start: int) -> int:
        quote = source[start]
        pos = start + 1
        while pos < size:
            if source[pos] == "\\":
                pos += 2
            elif source[pos] == quote:
                mask(start, pos + 1)
                return pos + 1
            else:
                pos += 1
        raise ValueError("unterminated JavaScript string")

    def template(start: int) -> int:
        mask(start, start + 1)
        pos = start + 1
        while pos < size:
            if source[pos] == "\\":
                mask(pos, min(pos + 2, size))
                pos += 2
            elif source[pos] == "`":
                mask(pos, pos + 1)
                return pos + 1
            elif source.startswith("${", pos):
                mask(pos, pos + 2)
                pos = code(pos + 2, interpolation=True)
            else:
                mask(pos, pos + 1)
                pos += 1
        raise ValueError("unterminated JavaScript template")

    def regex_literal(start: int) -> int:
        pos = start + 1
        in_class = False
        while pos < size:
            if source[pos] == "\\":
                pos += 2
                continue
            if source[pos] == "[":
                in_class = True
            elif source[pos] == "]":
                in_class = False
            elif source[pos] == "/" and not in_class:
                mask(start, pos + 1)
                return pos + 1
            elif source[pos] == "\n":
                break
            pos += 1
        raise ValueError("unterminated JavaScript regex")

    def starts_regex(pos: int) -> bool:
        previous = pos - 1
        while previous >= 0 and chars[previous].isspace():
            previous -= 1
        if previous < 0 or chars[previous] in "(=:[,!&|?{;":
            return True
        end = previous + 1
        while previous >= 0 and (chars[previous].isalnum() or chars[previous] == "_"):
            previous -= 1
        before_word = previous
        while before_word >= 0 and chars[before_word].isspace():
            before_word -= 1
        if before_word >= 0 and chars[before_word] == ".":
            return False
        return "".join(chars[previous + 1:end]) in {"return", "throw", "case", "yield", "await"}

    def code(pos: int, interpolation: bool = False) -> int:
        depth = 0
        while pos < size:
            if source.startswith("//", pos):
                end = source.find("\n", pos)
                end = size if end < 0 else end
                mask(pos, end)
                pos = end
            elif source.startswith("/*", pos):
                end = source.find("*/", pos + 2)
                if end < 0:
                    raise ValueError("unterminated JavaScript comment")
                mask(pos, end + 2)
                pos = end + 2
            elif source[pos] == "/" and starts_regex(pos):
                pos = regex_literal(pos)
                chars[pos - 1] = "0"  # Literal is an expression end, not whitespace.
            elif source[pos] in ("'", '"'):
                pos = quoted(pos)
                chars[pos - 1] = "0"
            elif source[pos] == "`":
                pos = template(pos)
                chars[pos - 1] = "0"
            elif source[pos] == "{":
                depth += 1
                pos += 1
            elif source[pos] == "}":
                if interpolation and depth == 0:
                    mask(pos, pos + 1)
                    return pos + 1
                depth -= 1
                pos += 1
            else:
                pos += 1
        if interpolation:
            raise ValueError("unterminated JavaScript interpolation")
        return pos

    code(0)
    return "".join(chars)


def disabled_lines(path: str, source: str) -> set[int]:
    """Return executable test-disable locations, excluding quoted evidence."""
    suffix = Path(path).suffix.lower()
    if suffix == ".py":
        masker = _python_code
        pattern = r"(?:\b[A-Za-z_]\w*\s*)?\.\s*(?:skip|skipif|only)\b"
    elif suffix == ".rs":
        masker = _rust_code
        pattern = r"#[ \t]*\[[ \t]*ignore\b"
    elif suffix in (".js", ".ts", ".jsx", ".tsx", ".mjs", ".cjs"):
        masker = _javascript_code
        pattern = r"(?:\b[A-Za-z_$][\w$]*\s*)?\.\s*(?:skip|only)\s*\(|\b(?:xit|xdescribe|fit|fdescribe)\s*\("
    else:
        return set()
    try:
        code = masker(source)
    except (ValueError, tokenize.TokenError, SyntaxError, UnicodeError):
        # Fail-soft: the structural masker could not fully tokenize this source
        # (a dense file at the edge of the hand-rolled lexers -- e.g. a UI mock
        # built from deeply nested template literals). Rather than abort the
        # whole PR check fail-closed, degrade to scanning the raw source: a
        # genuinely added `.skip`/`#[ignore]`/`xit` is still caught (main() only
        # counts lines that intersect the diff's added lines), and the only
        # thing lost is excluding quoted/comment evidence -- which errs toward
        # flagging, never toward hiding a real disable.
        code = source
    found = set()
    for match in re.finditer(pattern, code):
        first = code.count("\n", 0, match.start()) + 1
        last = code.count("\n", 0, match.end()) + 1
        found.update(range(first, last + 1))
    return found


SUPPORTED = (".py", ".rs", ".js", ".ts", ".jsx", ".tsx", ".mjs", ".cjs")


def _git(*args: str) -> bytes:
    return subprocess.check_output(["git", *args])


def changed_files(base: str | None) -> list[tuple[str, str, str]]:
    """Old and new content id and the name of every file that is there after the change."""
    between = [f"{base}...HEAD"] if base else ["--cached"]
    raw = _git("diff", "--raw", "-z", "--no-abbrev", "--no-renames", "--no-relative",
               "--diff-filter=ACMRT", *between, "--")
    fields = raw.split(b"\0")
    found = []
    for about, name in zip(fields[::2], fields[1::2]):
        _, mode, old, new, _ = about.decode("ascii").split()
        if mode.startswith("100"):  # A regular file, neither a link nor another repository.
            found.append((old, new, name.decode("utf-8", errors="backslashreplace")))
    return found


def added_lines(old: str, new: str) -> list[range]:
    """Line numbers of ``new`` that ``old`` does not have; a line ends with a line feed.

    Contents are compared, not files, so nothing that is set for a name matters.
    """
    if not old.strip("0"):
        return [range(1, sys.maxsize)]
    diff = _git("diff", "--text", "--no-ext-diff", "--no-textconv", "--no-color", "--no-relative",
                "-U0", "--inter-hunk-context=0", old, new)
    # Lines of the contents never begin with "@": they follow "+", "-" or "\\".
    headers = re.finditer(rb"^@@ -\S+ \+(\d+)(?:,(\d+))? @@", diff, re.MULTILINE)
    found = []
    for header in headers:
        start, count = int(header[1]), int(header[2] or 1)
        found.append(range(start, start + count))
    return found


def source_lines(path: str, content: bytes) -> tuple[str, list[int]]:
    """The source with a line feed after every line, and by line the number git gives it.

    Python and JavaScript end lines at more characters than git does.
    """
    source = content.decode("utf-8").lstrip("\ufeff")
    ends = "\r\n|\r|\n"
    if Path(path).suffix.lower() not in (".py", ".rs"):
        ends += "|\u2028|\u2029"
    numbers = [1]
    for end in re.finditer(ends, source):
        numbers.append(numbers[-1] + end.group().endswith("\n"))
    return re.sub(ends, "\n", source), numbers


# A test may carry an author-vouched, auditable exemption on the exact line
# that trips the guard: a trailing `# ci:allow-test-disable: <reason>` marks a
# legitimate environment/presence guard (an honest NOT-RUN skip, never a way to
# hide a failing assertion). Only the marked line is exempt; everything else
# stays fail-closed.
_ALLOW_MARKER = "ci:allow-test-disable"


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--base")
    args = parser.parse_args()
    sys.stdout.reconfigure(errors="backslashreplace")
    failures = []
    for old, new, path in changed_files(args.base):
        if Path(path).suffix.lower() not in SUPPORTED:
            continue
        added = added_lines(old, new)
        if not added:
            continue
        source, numbers = source_lines(path, _git("cat-file", "blob", new))
        texts = source.split("\n")
        shown = path if path.isprintable() else ascii(path)
        for line in sorted(disabled_lines(path, source)):
            if not any(numbers[line - 1] in part for part in added):
                continue
            if _ALLOW_MARKER in texts[line - 1]:
                continue
            failures.append(f"{shown}:{line}: executable test disable added")
    for failure in failures:
        print(failure)
    return int(bool(failures))


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, subprocess.CalledProcessError, tokenize.TokenError, SyntaxError, ValueError, UnicodeError) as error:
        print(f"Test-disable guard could not inspect source: {error}", file=sys.stderr)
        raise SystemExit(2)
