#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# vi95_record_selftest.sh - the verdict record's writer (vi95_record.c,
# compiled for the host) against its reader (vi95_record.py), and the
# board-side script (vi95_record.py --board-script) against a fake devmem2
# that reads the writer's bytes. Nothing touches a board.
#
# gate-row: row: tools   verdin_imx95 probe verdict record: writer, reader, board script (vi95_record)
# gate-row: run: tools/probes/verdin_imx95/common/vi95_record_selftest.sh
# gate-row: rowkey: key_host_cc_python_row tools/probes/verdin_imx95/common
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
DEC="python3 -I $HERE/vi95_record.py"
T=$(mktemp -d "${TMPDIR:-/tmp}/vi95_record.XXXXXX") || exit 1
trap 'rm -rf "$T"' EXIT
fails=0
fail() {
    echo "FAIL: $*"
    fails=$((fails + 1))
}

# the writer as the probe drives it: one line of stdin per append, then the
# whole area into $1; "end" marks it ended, "cut" sets VI95_REC_CUT
cat > "$T/writer.c" <<'EOF'
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "vi95_record.h"
static uint32_t area[VI95_REC_SIZE / 4];
int main(int argc, char **argv)
{
	static char line[4096];
	struct vi95_rec r;
	int end = 0;
	FILE *f;
	memset(area, 0xa5, sizeof(area)); /* what DRAM held before */
	vi95_rec_init(&r, area, 0x12345678u);
	for (int i = 2; i < argc; i++) {
		end |= strcmp(argv[i], "end") == 0;
		if (strcmp(argv[i], "cut") == 0)
			r.flags |= VI95_REC_CUT;
	}
	while (fgets(line, sizeof(line), stdin))
		vi95_rec_append(&r, line, strlen(line));
	if (end)
		vi95_rec_end(&r);
	f = fopen(argv[1], "wb");
	if (!f || fwrite(area, 1, sizeof(area), f) != sizeof(area) || fclose(f))
		return 1;
	return 0;
}
EOF
${CC:-cc} -std=c11 -Wall -Wextra -Werror -I "$HERE" -o "$T/writer" "$T/writer.c" "$HERE/vi95_record.c" ||
    { echo "FAIL: the writer does not compile"; exit 1; }

# a fake devmem2 on PATH: "devmem2 ADDR w" prints the word of $VI95_AREA at
# ADDR - base as devmem2 does; a write (a third argument) fails the test
mkdir "$T/bin"
cat > "$T/bin/devmem2" <<'EOF'
#!/bin/sh
[ $# = 2 ] && [ "$2" = w ] || { echo "devmem2: called with '$*', not 'ADDR w'" >> "$VI95_LOG"; exit 9; }
off=$(($1 - VI95_BASE))
v=$(od -A n -t x4 -j "$off" -N 4 "$VI95_AREA" | tr -d ' ')
echo "/dev/mem opened."
echo "Memory mapped at address 0xffff9b1c0000."
printf 'Value at address 0x%X (0xffff9b1c%04x): 0x%s\n' "$1" "$((off & 0xfff))" "$(echo "$v" | tr a-f A-F)"
echo x >> "$VI95_CALLS"
EOF
chmod +x "$T/bin/devmem2"
base=$(sed -n 's/^#define VI95_REC_PHYS *\(0x[0-9a-fA-F]*\)u.*/\1/p' "$HERE/vi95_record.h")
[ -n "$base" ] || { echo "FAIL: no VI95_REC_PHYS in vi95_record.h"; exit 1; }
$DEC --board-script > "$T/read.sh" || { echo "FAIL: --board-script"; exit 1; }
printf '%s\n' "        80000000-80ffffff : reserved" "        81000000-89ffffff : System RAM" > "$T/iomem"
# board AREA OUT: the board script on the fake board
board() {
    : > "$T/calls"
    PATH="$T/bin:$PATH" VI95_AREA=$1 VI95_BASE=$base VI95_LOG=$T/devmem.log VI95_CALLS=$T/calls \
        VI95_IOMEM=$T/iomem sh "$T/read.sh" > "$2"
}

# the probe's lines (the README's, shortened)
cat > "$T/lines" <<'EOF'
imx95_lvds_ids: build v0.0-1-gabcdef0
imx95_lvds_ids: wdog found CS 0x00002900 TOVAL 0x00000400 (stopped); armed rc 0 CS 0x000021a0 TOVAL 0x00007530 timeout 60000 ms
imx95_lvds_ids: before pd 13 state = 0x40000000 (rc 0)
imx95_lvds_ids: clk 37 (LDBPLL_VCO) = off, 0 Hz, permissions 0xe0000000 (state parent rate) [rc 5 2 1, SUCCESS SUCCESS SUCCESS]
imx95_lvds_ids: pd 13 set 0x00000000, reads 0x00000000 (rc 0)
imx95_lvds_ids: dpu 0x4b400000 = 0x21260400
imx95_lvds_ids: PASS lvds csr 0x00000014 0x00082221 0x00001075 0x00000000, dpu id 0x21260400 (the dump's), LDB PLL and TPM5 permitted
EOF

# 1. the area's bytes: the same lines, ended
"$T/writer" "$T/a.bin" end < "$T/lines" || fail "writer"
$DEC "$T/a.bin" > "$T/out" 2> "$T/err"
rc=$?
[ "$rc" = 0 ] || fail "bytes: exit $rc, not 0: $(cat "$T/err")"
cmp -s "$T/out" "$T/lines" || fail "bytes: the lines differ: $(diff "$T/lines" "$T/out")"
grep -q '^vi95_record: ended' "$T/err" || fail "bytes: no 'ended' note: $(cat "$T/err")"
grep -q 'stamp 0x12345678' "$T/err" || fail "bytes: no stamp: $(cat "$T/err")"

# 2. through the board script and the fake devmem2: the same lines, only the
#    header and the text's words read, devmem2 only as 'ADDR w'
board "$T/a.bin" "$T/raw.txt"
$DEC "$T/raw.txt" > "$T/out" 2> "$T/err"
rc=$?
[ "$rc" = 0 ] || fail "board script: exit $rc, not 0: $(cat "$T/err")"
cmp -s "$T/out" "$T/lines" || fail "board script: the lines differ: $(diff "$T/lines" "$T/out")"
want=$((8 + ($(wc -c < "$T/lines") + 3) / 4))
[ "$(wc -l < "$T/calls")" = "$want" ] || fail "board script: $(wc -l < "$T/calls") devmem2 reads, not the record's $want words"
[ ! -s "$T/devmem.log" ] || fail "board script: $(cat "$T/devmem.log")"
grep -q "^vi95_record: /proc/iomem: $base is in 'reserved'" "$T/err" || fail "board script: no iomem note: $(cat "$T/err")"
grep -q "^vi95_record: board: end, $want words" "$T/err" || fail "board script: its end remark not repeated: $(cat "$T/err")"
# the same from stdin
$DEC < "$T/raw.txt" > "$T/out" 2>/dev/null && cmp -s "$T/out" "$T/lines" || fail "stdin: the lines differ"

# 3. the words as od prints them
od -A n -t x4 -v "$T/a.bin" > "$T/od.txt"
$DEC "$T/od.txt" > "$T/out" 2>/dev/null && cmp -s "$T/out" "$T/lines" || fail "od words: the lines differ"

# 4. not ended (a hang before vi95_probe_end): the lines, exit 0, the note
"$T/writer" "$T/b.bin" < "$T/lines" || fail "writer"
$DEC "$T/b.bin" > "$T/out" 2> "$T/err"
rc=$?
[ "$rc" = 0 ] || fail "not ended: exit $rc, not 0"
cmp -s "$T/out" "$T/lines" || fail "not ended: the lines differ"
grep -q '^vi95_record: NOT ended' "$T/err" || fail "not ended: no note: $(cat "$T/err")"

# 5. no record: w0 not the magic (the area as DRAM held it, or cleared);
#    the board script then reads the header only
python3 -I -c 'import sys; sys.stdout.buffer.write(b"\xa5" * 65536)' > "$T/c.bin"
board "$T/c.bin" "$T/raw.txt"
[ "$(wc -l < "$T/calls")" = 8 ] || fail "no record: $(wc -l < "$T/calls") devmem2 reads, not the header's 8"
$DEC "$T/raw.txt" > "$T/out" 2> "$T/err"
rc=$?
[ "$rc" = 3 ] || fail "no record: exit $rc, not 3"
[ ! -s "$T/out" ] || fail "no record: printed lines"
grep -q "^vi95_record: board: w0 is 'A5A5A5A5', not the magic" "$T/err" || fail "no record: the board's remark not repeated: $(cat "$T/err")"
: > "$T/empty"
$DEC "$T/empty" > /dev/null 2>&1
rc=$?
[ "$rc" = 3 ] || fail "empty input: exit $rc, not 3"

# 6. a text byte changed: broken (exit 4, nothing printed); --force prints
python3 -I -c '
import sys
d = bytearray(open(sys.argv[1], "rb").read()); d[40] ^= 1
open(sys.argv[2], "wb").write(d)' "$T/a.bin" "$T/d.bin"
$DEC "$T/d.bin" > "$T/out" 2> "$T/err"
rc=$?
[ "$rc" = 4 ] || fail "text changed: exit $rc, not 4"
[ ! -s "$T/out" ] || fail "text changed: printed lines without --force"
grep -q "BROKEN: the text's CRC" "$T/err" || fail "text changed: no CRC note: $(cat "$T/err")"
$DEC --force "$T/d.bin" > "$T/out" 2>/dev/null
[ "$(wc -l < "$T/out")" = "$(wc -l < "$T/lines")" ] || fail "--force: not the record's lines"

# 7. a header word changed (a reset between two header writes): broken
python3 -I -c '
import sys
d = bytearray(open(sys.argv[1], "rb").read()); d[12] ^= 1
open(sys.argv[2], "wb").write(d)' "$T/a.bin" "$T/e.bin"
$DEC "$T/e.bin" > /dev/null 2> "$T/err"
rc=$?
[ "$rc" = 4 ] || fail "header changed: exit $rc, not 4"
grep -q "BROKEN: the header's CRC" "$T/err" || fail "header changed: no CRC note: $(cat "$T/err")"

# 8. more lines than the area holds: the first ones whole, the rest dropped
python3 -I -c '
for i in range(2000):
    print("imx95_lvds_ids: line %04d of a long run, to fill the area" % i)' > "$T/many"
"$T/writer" "$T/f.bin" end < "$T/many" || fail "writer"
$DEC "$T/f.bin" > "$T/out" 2> "$T/err"
rc=$?
[ "$rc" = 0 ] || fail "full: exit $rc, not 0: $(cat "$T/err")"
grep -q '^vi95_record: a line did not fit' "$T/err" || fail "full: no dropped note"
n=$(wc -l < "$T/out")
[ "$n" -gt 0 ] && head -n "$n" "$T/many" | cmp -s - "$T/out" || fail "full: the kept lines are not the first ones"

# 9. the cut flag
"$T/writer" "$T/g.bin" end cut < "$T/lines" || fail "writer"
$DEC "$T/g.bin" 2>&1 >/dev/null | grep -q "^vi95_record: a line was longer" || fail "cut: no note"

# 10. System RAM at the address (a device tree without the no-map reserve)
printf '%s\n' "# iomem: 80000000-8fffffff : System RAM" > "$T/h.txt"
od -A n -t x4 -v "$T/a.bin" >> "$T/h.txt"
$DEC "$T/h.txt" 2>&1 >/dev/null | grep -q "is System RAM" || fail "System RAM: no note"

# 11. usage
$DEC --nope > /dev/null 2>&1
rc=$?
[ "$rc" = 2 ] || fail "usage: exit $rc, not 2"

if [ "$fails" = 0 ]; then
    echo "vi95_record_selftest: ok"
else
    echo "vi95_record_selftest: $fails failed"
    exit 1
fi
