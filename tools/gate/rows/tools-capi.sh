#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The no_std archive crate, which every product build and every board pair go
# through (capi/, `cargo build -p yakogl-capi`), and the api coverage rows
# that read the archive. The build arguments are here once (CAPI_BUILD), so
# the readers find the archive in the target directory of the build that
# made it (cargo_target, tools/gate/cargo.sh); the lane orders them after it.
#
# build: no other row covers the archive crate: the test rows all carry
# `host-test`, which links std, so anything the library reaches can call into
# std and pass them all; this is the only row that says "this compiles for a
# target with no operating system" (the crate has no libm). Built as the
# offline images take it (the Mesa reference as the table,
# `mesa-reference-table`), the configuration with the most exported entry
# points.
#
# coverage: tools/api_coverage.py reads gl2.h + egl.h (declared), `nm`s the
# archive (exported), and parses the PROCS table in src/gl/egl.rs
# (procaddress), so a header cannot promise an entry point the archive does
# not carry, and eglGetProcAddress cannot answer for a name that is not
# exported (or the other way round).
#
# pinned: the population, not only its zero. A declared-but-not-exported name
# does not fail api_coverage.py itself (a documented gap, not an
# inconsistency of ours: the tool's docstring), so its count is pinned here:
# 0 for the ES 2.0 core (gl2.h) and 0 for the EGL 1.x core (egl.h). An entry
# point lost and one gained without this pin moving are both a red row.
# gate-row: row: build   yakogl-capi (no_std)
# gate-row: run: tools/gate/rows/tools-capi.sh build
# gate-row: scope: pvr tools
# gate-row: uses: w:capi-debug
#
# gate-row: row: tools   api coverage: gl2.h + egl.h vs exported vs eglGetProcAddress
# gate-row: run: tools/gate/rows/tools-capi.sh coverage
# gate-row: scope: tools pvr
# gate-row: uses: r:capi-debug
# gate-row: reads: **/*.rs include/EGL/** include/GLES2/** include/GLES3/** src/gl/**
# gate-row:   tools/api_coverage.py tools/gate/cargo.sh
#
# gate-row: row: tools   api coverage: 0 ES 2.0 core + 0 EGL 1.x core entry points missing from the exports
# gate-row: run: tools/gate/rows/tools-capi.sh pinned
# gate-row: scope: tools pvr
# gate-row: uses: r:capi-debug
# gate-row: reads: **/*.rs include/EGL/** include/GLES2/** include/GLES3/** src/gl/**
# gate-row:   tools/api_coverage.py tools/gate/cargo.sh
set -u
. tools/gate/cargo.sh
cargo_state row
CAPI_BUILD=(build -p yakogl-capi --features gpu-powervr,mesa-reference-table)
archive=$(cargo_target "${CAPI_BUILD[@]}")/debug/libyakogl_capi.a

case "${1-}" in
build) cargo "${CAPI_BUILD[@]}" ;;
coverage) python3 tools/api_coverage.py --capi-artifact "$archive" ;;
pinned)
  python3 -c '
import re, subprocess, sys
out = subprocess.run([sys.executable, "tools/api_coverage.py", "--capi-artifact", sys.argv[1]], capture_output=True, text=True).stdout
line = next((l for l in out.splitlines() if l.startswith("PINNED ")), None)
if line is None:
    print("no PINNED line in api_coverage.py output"); sys.exit(1)
m = re.match(r"PINNED missing_gl2=(\d+) missing_egl=(\d+)", line)
missing_gl2, missing_egl = int(m.group(1)), int(m.group(2))
print(line)
sys.exit(0 if (missing_gl2, missing_egl) == (0, 0) else 1)' "$archive"
  ;;
*) echo "usage: tools/gate/rows/tools-capi.sh build|coverage|pinned" >&2; exit 2 ;;
esac
