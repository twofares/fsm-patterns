#!/usr/bin/env python3
"""Fail if a pure policy module names the live boundary."""

import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parents[1]
FORBIDDEN = (
    "crate::timer",
    "crate::boundary",
    "crate::bag",
    "VirtualClock",
    "TimerPort",
    "RecordingBag",
    "CrossCuttingEnv",
    "apply_accepted",
    "apply_offer",
    "apply_refusal",
    "apply_fragments",
)


def main() -> int:
    failed = False
    for path in sorted((ROOT / "src").glob("*/policy.rs")):
        text = path.read_text()
        for token in FORBIDDEN:
            if token in text:
                print(f"{path.relative_to(ROOT)}: forbidden {token}", file=sys.stderr)
                failed = True
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
