#!/usr/bin/env python3
"""Lists sizes in the phone app that are not on its scale, which the comment
above `mattyTheme` in apps/mobile/lib/theme.dart explains. Exits non-zero when
any are found. A size that has to differ says why in a comment that ends its
line or stands above it: `// Off the scale: the reason.`"""
import re
import sys
from pathlib import Path

LIB = Path(__file__).resolve().parent.parent / "apps/mobile/lib"
NUMBER = r"(?<![\w.])(\d+(?:\.\d+)?|\.\d+)(?![\w.])"
CALL = r"\((?:[^()]|\([^()]*\))*\)"

# What to look at, what a number in it may be, and what to call it.
RULES = [
    # 2 is half of the least space, inside one thing.
    ("space", {0, 2, 4, 8, 12, 16, 24, 32}, rf"\.(?:all|only|symmetric|fromLTRB)(?!\([^()]*(?:[Tt]opLeft|circular|color:)){CALL}"),
    ("space", {0, 4, 8, 12, 16, 24, 32}, r"\b(?:spacing|runSpacing): [\d.]+"),
    ("space", {4, 8, 12, 16, 24, 32, 40}, r"SizedBox\((?:width|height): [\d.]+\)"),
    ("icon", {16, 20, 24}, r"\bIcon\((?:[^()]|\([^()]*\))*?\bsize: [\d.]+"),
    ("picture", {16, 24, 32, 40, 56, 96}, r"\b(?:Avatar|PresenceAvatar|TeamTile|TeamIcon)\((?:[^()]|\([^()]*\))*?\bsize: [\d.]+"),
    ("corner", {4, 8, 10}, r"\bcircular\([\d.]+\)"),
    ("row", {44, 52, 60, 72}, r"\bminTileHeight: [^,\n]+"),
    ("text", set(), r"\bfontSize: [^,)*\n]+[,)\n]"),
]


def without_words(code):
    """Blanks comments and what is in quotes, and keeps every position."""
    blank = lambda found: re.sub(r"[^\n]", " ", found[0])
    return re.sub(r"//[^\n]*|r?'''[\s\S]*?'''|'(?:\\.|[^'\\\n])*'", blank, code)


def main():
    found = []
    for path in sorted(LIB.glob("*.dart")):
        # The scale itself, and the logo.
        if path.name in ("theme.dart", "welcome.dart"):
            continue
        text = path.read_text()
        lines = text.split("\n")
        code = without_words(text)
        for name, allowed, pattern in RULES:
            for match in re.finditer(pattern, code):
                for number in re.finditer(NUMBER, match[0]):
                    if float(number[1]) in allowed:
                        continue
                    line = code.count("\n", 0, match.start() + number.start())
                    above = line - 1
                    while above >= 0 and lines[above].lstrip().startswith("//"):
                        above -= 1
                    if "Off the scale:" in "\n".join(lines[above + 1 : line + 1]):
                        continue
                    found.append(f"{path.name}:{line + 1}: {name} {number[1]}: {lines[line].strip()}")
    for row in dict.fromkeys(found):
        print(row)
    if found:
        print(f"\n{len(set(found))} sizes are off the scale in apps/mobile/lib/theme.dart.", file=sys.stderr)
    return bool(found)


if __name__ == "__main__":
    sys.exit(main())
