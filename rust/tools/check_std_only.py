#!/usr/bin/env python3
"""Fail if Cargo.toml declares a dependency table."""

import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
HEADER = re.compile(
    r"""(?x)
    ^\s*\[
        (?:
            (?:dependencies|dev-dependencies|build-dependencies)(?:\.[^]]+)?
            |
            target\.[^]]+\.(?:dependencies|dev-dependencies|build-dependencies)(?:\.[^]]+)?
        )
    \]\s*(?:\#.*)?$
    """
)


def main() -> int:
    text = (ROOT / "Cargo.toml").read_text()
    found = [line.strip() for line in text.splitlines() if HEADER.match(line)]
    if found:
        print("Cargo.toml must stay std-only:", file=sys.stderr)
        for line in found:
            print(line, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
