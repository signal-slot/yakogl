#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The GLES3 mustpass list (tools/cts/gen-gles3-mustpass.sh at VK-GL-CTS
# 93bca01): its count is pinned, so a list regenerated from another
# checkout fails here until the pin is changed on purpose, and a tally that
# read a shorter file would never learn of the missing cases.
# gate-row: row: tools   gles3-mustpass: 42,810 cases, sorted, unique, all GLES3
# gate-row: run: python3 tools/cts/gles3-mustpass-check.py
# gate-row: reads: tools/cts/gles3-mustpass.txt
"""The GLES3 mustpass list holds 42,810 cases, sorted, unique, all GLES3.

usage: tools/cts/gles3-mustpass-check.py

tools/cts/gles3-mustpass.txt is what tools/cts/gen-gles3-mustpass.sh made at
VK-GL-CTS 93bca01. Its count is pinned: a list made again from another
checkout fails here until the pin is changed on purpose, and a tally that
read a shorter file would never learn of the cases it lost. Prints the
count; exits 1 when the list is not that.
"""
import sys
from pathlib import Path

CASES = 42810
LIST = Path(__file__).with_name("gles3-mustpass.txt")


def main():
    if len(sys.argv) != 1:
        sys.exit(__doc__)
    lines = LIST.read_text().splitlines()
    ok = len(lines) == CASES and lines == sorted(set(lines)) and all(x.startswith("dEQP-GLES3.") for x in lines)
    print(len(lines), "cases")
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
