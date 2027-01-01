#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# fb_row_test.sh: the frame dump's row text on the host, from the image's
# encoder to the decoder. Compiles fb_row_test.c against src/gm_fb_row.h, the
# header main.cpp makes each "glmark2-fb:" row with, decodes its log with
# tools/cts/glmark2-fb.py and compares every row's bytes. Then it damages one
# line at a time: only that row is lost. Exit 1 on a difference.
#
#   fb_row_test.sh
#
# gate-row: row: host    glmark2 frame dump rows: encoded in C, decoded by glmark2-fb.py
# gate-row: run: driver/samples/zephyr/glmark2/host/fb_row_test.sh
# gate-row: rowkey: key_host_cc_python_row driver/samples/zephyr/glmark2/host
# gate-row:   driver/samples/zephyr/glmark2/src/gm_fb_row.h tools/cts/glmark2-fb.py
set -euo pipefail

here=$(cd "$(dirname "$0")" && pwd)
top=$(cd "$here/../../../../.." && pwd)
out=$(mktemp -d "${TMPDIR:-/tmp}/fb_row_test.XXXXXX")
trap 'rm -rf "$out"' EXIT

${CC:-cc} -std=c11 -Wall -Wextra -Werror -g -O1 \
  -fsanitize=address,undefined -fno-sanitize-recover=undefined \
  -I"$here/../src" -o "$out/fb_row_test" "$here/fb_row_test.c"
"$out/fb_row_test" "$out/log" "$out/rgb"

python3 -I - "$top/tools/cts/glmark2-fb.py" "$out/log" "$out/rgb" <<'PY'
import importlib.util
import sys

sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("fb", sys.argv[1])
fb = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fb)
with open(sys.argv[2]) as f:
    lines = f.read().splitlines()
with open(sys.argv[3], "rb") as f:
    want = f.read()


def decode(ls):
    """-> per dump: its rows, None where bad"""
    return [fb.rows_of(d, None)[2] for d in fb.split("\n".join(ls))[0]]


def fail(what):
    sys.exit("fb_row_test: FAIL " + what)


good = decode(lines)
if any(r is None for rows in good for r in rows):
    fail("a row does not decode")
if b"".join(r for rows in good for r in rows) != want:
    fail("decoded bytes differ")
if not any(" r:" in x for x in lines):
    fail("no row in runs")

# the widest dump, one line damaged at a time
start = max(i for i, x in enumerate(lines) if x.endswith(" begin"))
dump = lines[start:]
whole = good[-1]
for y in range(len(whole)):
    line = dump[1 + y]
    head = line.rindex(" ") + 1
    mid = (head + len(line)) // 2
    for damaged in ([], [line[:mid]], [line[:mid] + line[mid + 1:]],
                    [line[:head + 4] + ("A" if line[head + 4] != "A" else "B") + line[head + 5:]]):
        got = decode(dump[:1 + y] + damaged + dump[2 + y:])
        if len(got) != 1 or got[0][y] is not None or got[0][:y] + got[0][y + 1:] != whole[:y] + whole[y + 1:]:
            fail("row %d damaged %r: not that row alone" % (y, damaged[:1]))
print("fb_row_test: ok (%d rows of %d dumps)" % (sum(map(len, good)), len(good)))
PY
