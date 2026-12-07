#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The population of tools/api_coverage.py's result, not only its zero.

usage: tools/api_coverage_pins.py <yakogl-capi archive>

A declared-but-not-exported name does not fail api_coverage.py itself (that
is a documented gap, not an inconsistency of ours -- see the tool's
docstring), so its count is pinned here instead. Both are 0 today: the ES
2.0 core (gl2.h) and the EGL 1.x core (egl.h) are both fully exported. A
regression (an entry point lost) and a silent improvement (one gained
without updating this pin) are both a red row, never a quiet pass. The
gate's row is in tools/check.rows.
"""
import os
import re
import subprocess
import sys


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    tool = os.path.join(os.path.dirname(os.path.abspath(__file__)), "api_coverage.py")
    out = subprocess.run([sys.executable, tool, "--capi-artifact", sys.argv[1]],
                         capture_output=True, text=True).stdout
    line = next((l for l in out.splitlines() if l.startswith("PINNED ")), None)
    if line is None:
        print("no PINNED line in api_coverage.py output")
        return 1
    m = re.match(r"PINNED missing_gl2=(\d+) missing_egl=(\d+)", line)
    missing_gl2, missing_egl = int(m.group(1)), int(m.group(2))
    print(line)
    return 0 if (missing_gl2, missing_egl) == (0, 0) else 1


if __name__ == "__main__":
    sys.exit(main())
