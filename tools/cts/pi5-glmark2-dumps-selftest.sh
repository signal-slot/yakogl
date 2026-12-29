#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Dry-run self-test of tools/cts/pi5-glmark2-dumps.sh: the Pi 5 image config
# (rpi_5, frame dump, one scene, --off-screen) and the build and run command
# lines for a scene, without a board and without a build. Then `run` against a
# fake board.sh and synthetic consoles: which records it decodes and which
# scenes it counts as captured.
# gate-row: row: tools   pi5-glmark2-dumps-selftest.sh (the Pi 5 frame-dump image config, command lines and run)
# gate-row: run: no_board_env tools/cts/pi5-glmark2-dumps-selftest.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
T=$HERE/pi5-glmark2-dumps.sh
fail() { echo "pi5-glmark2-dumps-selftest: $*" >&2; exit 1; }

"$T" --self-test > /dev/null || fail "the script's own --self-test"

# the sample's board files give the rpi_5 image the V3D 7.1 table and the
# frame dump option exists to be set
grep -qx 'CONFIG_YAKOGL_GPU_V3D71=y' "$REPO/driver/samples/zephyr/glmark2/boards/rpi_5.conf" || fail "rpi_5.conf lacks gpu-v3d71"
grep -q '^config GLMARK2_FRAME_DUMP' "$REPO/driver/samples/zephyr/glmark2/Kconfig" || fail "no GLMARK2_FRAME_DUMP in the sample's Kconfig"

b=$("$T" --dry-run build /nonexistent-img 1) || fail "dry-run build"
[ "$(wc -l <<< "$b")" = 1 ] || fail "one scene, one build line: $b"
for w in 'west build' '-b rpi_5' '-DCONFIG_GLMARK2_FRAME_DUMP=y' '-DCONFIG_GLMARK2_ARGS="--off-screen -b build:use-vbo=false"' '/nonexistent-img/gm01-build'; do
    grep -qF -- "$w" <<< "$b" || fail "build line lacks '$w': $b"
done
r=$("$T" --dry-run run /nonexistent-img /nonexistent-rec 1) || fail "dry-run run"
grep -qF 'tools/board.sh pi5 run /nonexistent-img/gm01-build/zephyr/zephyr.bin /nonexistent-rec gm01-build' <<< "$r" || fail "run line: $r"
grep -qF -- '--scene build' <<< "$r" || fail "decode line: $r"
# a dry run neither builds nor needs a console
[ ! -e /nonexistent-img ] || fail "dry run created a directory"
# a range names its scenes, in order
[ "$("$T" --dry-run build /nonexistent-img 1-3 | wc -l)" = 3 ] || fail "range 1-3"
# no address, UART path or credential is written in the scripts
if grep -En '[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+|/dev/tty' "$T" "$HERE/pi5-glmark2-dumps-selftest.sh" | grep -v 'selftest.sh:.*grep -En'; then fail "an address or UART path in a file"; fi

# run: a copy of the script in a scratch tree, so that its board.sh is a fake
tmp=$(mktemp -d "${TMPDIR:-/tmp}/pi5-glmark2-dumps-selftest.XXXXXX") || fail "mktemp"
trap 'rm -rf "$tmp"' EXIT
mkdir -p "$tmp/tools/cts" "$tmp/img/gm01-build/zephyr"
cp "$T" "$HERE/glmark2-fb.py" "$HERE/glmark2-pictures.txt" "$tmp/tools/cts/"
echo image > "$tmp/img/gm01-build/zephyr/zephyr.bin"
# the fake: a new record holding $FAKE_CONSOLE (none when unset), exit $FAKE_RC
cat > "$tmp/tools/board.sh" <<'EOF'
#!/bin/bash
if [ -n "${FAKE_CONSOLE:-}" ]; then
    r=$4/20260102-0000-$5-00000000
    mkdir -p "$r" && cp "$FAKE_CONSOLE" "$r/console.txt"
fi
exit "$FAKE_RC"
EOF
chmod +x "$tmp/tools/board.sh"

# consoles of a one-scene dump image that scored 0
python3 -I - "$tmp" <<'EOF' || fail "consoles"
import base64, binascii, importlib.util, sys
d = sys.argv[1]
sys.dont_write_bytecode = True
spec = importlib.util.spec_from_file_location("fb", d + "/tools/cts/glmark2-fb.py")
fb = importlib.util.module_from_spec(spec)
spec.loader.exec_module(fb)
w, h = 80, 60
rows = [bytes((x + y + c) & 255 for x in range(w) for c in range(3)) for y in range(h)]
probes, c, cq, mean = fb.picture_value(w, h, rows)
scene = "[build] use-vbo=false"
dump = ["glmark2-fb: %s %dx%d begin" % (scene, w, h)]
dump += ["glmark2-fb: %d %04x %s" % (y, fb.crc16(r), base64.b64encode(r).decode())
         for y, r in enumerate(rows)]
dump += ["glmark2-fb: end crc32 %08x" % (binascii.crc32(b"".join(rows)) & 0xFFFFFFFF)]
pic = ["glmark2-picture: %s: %dx%d; probes c %s00, tl %s00, tr %s00, bl %s00, br %s00; "
       "crc16 %04x, crc16q %04x; mean %d %d %d; black no"
       % ((scene, w, h) + tuple(p.hex() for p in probes) + (c, cq) + tuple(mean))]


def end(failed):
    return ["glmark2: score 0: %d scenes ran, %d failed, 0 unsupported (1 list entries)"
            % (1 - failed, failed), "glmark2: FAIL rc=-5"]


# "failed": one scene ran and one failed
partly = ["glmark2: score 0: 1 scenes ran, 1 failed, 0 unsupported (2 list entries)"]
for name, lines in (("whole", dump + pic + end(0)), ("damaged", dump[:5] + dump[6:] + pic + end(0)),
                    ("nodump", end(0)), ("nopicture", dump + end(0)), ("failed", dump + pic + partly),
                    ("nosummary", dump + pic)):
    with open("%s/%s.txt" % (d, name), "w") as f:
        f.write("".join("00:00:00 %s\n" % x for x in lines))
EOF

# run_case NAME CONSOLE BOARD-RC: status in $st, output in $out, the fake's
# record (made only with a CONSOLE) in $new
run_case() {
    mkdir -p "$tmp/rec-$1"
    out=$(FAKE_CONSOLE=${2:+$tmp/$2.txt} FAKE_RC=$3 BOARD_CONSOLE_LOG=$tmp/console \
        "$tmp/tools/cts/pi5-glmark2-dumps.sh" run "$tmp/img" "$tmp/rec-$1" 1 2>&1)
    st=$?
    new=$tmp/rec-$1/20260102-0000-gm01-build-00000000
}

# a score-0 run with a whole dump: captured, board.sh's exit code beside it
run_case score0 whole 4
[ "$st" = 0 ] && [ -s "$new/gm01-build.png" ] || fail "score 0, whole dump: $st $out"
grep -qF 'gm01-build: captured, board.sh exit 4:' <<< "$out" || fail "score 0: $out"
run_case clean whole 0
[ "$st" = 0 ] && grep -qF 'captured, board.sh exit 0:' <<< "$out" || fail "exit 0: $st $out"
# a damaged dump: no PNG under the record's name
run_case damaged damaged 4
[ "$st" = 1 ] && [ ! -e "$new/gm01-build.png" ] && [ -s "$new/gm01-build.damaged.png" ] || fail "damaged dump: $st $out"
grep -qF 'not captured, board.sh exit 4: damaged or missing dump' <<< "$out" || fail "damaged dump: $out"
# no dump; a dump with no picture line; a failed scene; no summary line
for c in nodump nopicture failed nosummary; do
    run_case "$c" "$c" 0
    [ "$st" = 1 ] && grep -qF 'not captured, board.sh exit 0:' <<< "$out" || fail "$c: $st $out"
done
# no record
run_case norecord '' 3
[ "$st" = 1 ] && grep -qF 'not captured, board.sh exit 3: no new record' <<< "$out" || fail "no record: $st $out"
# only an old record of the label (a whole one, dated after the fake's): not read
old=$tmp/rec-old/29990101-0000-gm01-build-11111111
mkdir -p "$old" && cp "$tmp/whole.txt" "$old/console.txt"
run_case old '' 3
[ "$st" = 1 ] && grep -qF 'no new record' <<< "$out" && [ ! -e "$old/gm01-build.png" ] || fail "only an old record: $st $out"
# and beside it the new record is the one decoded
run_case old damaged 4
[ "$st" = 1 ] && [ -s "$new/gm01-build.damaged.png" ] && [ ! -e "$old/gm01-build.png" ] || fail "old record beside a new one: $st $out"
echo "pi5-glmark2-dumps-selftest: ok"
