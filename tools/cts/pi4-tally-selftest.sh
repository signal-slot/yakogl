#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: src/core/** src/shaderc/online/mali/Cargo.toml
# gate-reads: Cargo.lock Cargo.toml build.rs capi/Cargo.toml driver/compat/** driver/rust/Cargo.toml
# gate-reads: driver/rust/src/* driver/rust/src/board/*
# gate-reads: driver/samples/zephyr/boot_stage2/loader/Cargo.toml driver/src/pvr/generated/**
# gate-reads: driver/tools/pvrlab/runner/Cargo.toml examples/femtovg/check/Cargo.toml
# gate-reads: examples/slint/check/Cargo.toml examples/triangle-rust/Cargo.toml examples/triangle/**
# gate-reads: include/EGL/** include/GLES2/** include/GLES3/** src/* src/core/* src/gl/**
# gate-reads: src/mali/** src/msaa_hw/* src/osal/** src/pvr/** src/shaderc/* src/shaderc/online/*
# gate-reads: src/shaderc/online/mali/isa/Cargo.toml src/shaderc/online/powervr/**
# gate-reads: src/shaderc/online/vivante/** src/v3d/** src/vivante/** tests/reference/**
# gate-reads: third_party/mesa-26.2.1/src/imagination/csbgen/*
# gate-reads: third_party/mesa-26.2.1/src/imagination/include/* tools/board-session-lib.sh
# gate-reads: tools/board.sh tools/cts/deqp-uart-tally.py tools/cts/es2-accepted.txt
# gate-reads: tools/cts/es2-tree-gate.py tools/cts/gles2-mustpass.txt tools/cts/pi4-full-tree.txt
# gate-reads: tools/mali/panthor/Cargo.toml tools/precompile/** tools/rpi5/boot-config.sh
# gate-reads: tools/shaders/internal/es/fbload.frag tools/uboot-netboot-lib.sh tools/yakogl-tools/**
#
#   tools/cts/pi4-tally-selftest.sh
#
# Host-only check that `tools/board.sh pi4 tally <record>` prints stage 1's
# verdict lines for a Raspberry Pi 4 whole dEQP-GLES2 tree record
# (records/pi4/<YYYYMMDD-HHMM>-deqp-gles2-<sha8>/, one image per row of
# tools/cts/pi4-full-tree.txt), through tools/cts/es2-tree-gate.py with the
# real tools/cts/gles2-mustpass.txt and tools/cts/es2-accepted.txt (the
# defaults), and exits with the gate's status. Sample records, built under
# $TMPDIR from the real lists (every mustpass case dealt to the row whose
# filter selects it):
#   1. clean: Fail 0, NoResult 0, crashes 0, NotSupported 34, all names in
#      es2-accepted.txt, stage1: PASS, exit 0;
#   2. one case Fail: Fail 1 with its name, stage1: FAIL, exit 1;
#   3. one case without a result line: NoResult 1, stage1: FAIL, exit 1;
#   4. one extra NotSupported: NotSupported 35, the unaccepted name, exit 1.
# Needs cargo (yakogl-tools, built once as tools/board_selftest.sh does).
set -u
export LC_ALL=C
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
B=$REPO/tools/board.sh
D=$(mktemp -d "${TMPDIR:-.}/pi4-tally-selftest.XXXXXX") || exit 2
trap 'rm -rf "$D"' EXIT
pass=0
fail=0
ok()  { printf '  ok    %s\n' "$1"; pass=$((pass + 1)); }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
# want NAME COND OUTPUT: COND evaluated; the output printed when it fails
want() { if eval "$2"; then ok "$1"; else bad "$1"; printf '%s\n' "$3" | tail -30 | sed 's/^/        /'; fi; }

unset BOARD_HOST PI4_HOST BOARD_UART BOARD_BOOT SEL TREE_IMAGE TREE_IMAGE_DIR TREE_TAG TREE_ROWS TREE_PREV \
    BOARD_MUSTPASS BOARD_ACCEPTED RUN_BOUND RETURN_BOUND
(cd "$REPO" && cargo build -q -p yakogl-tools) || { echo "pi4-tally-selftest: cannot build yakogl-tools"; exit 2; }
td=$(cd "$REPO" && cargo metadata --no-deps --format-version 1 | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
export YAKOGL_TOOLS=$td/debug/yakogl-tools
[ -x "$YAKOGL_TOOLS" ] || { echo "pi4-tally-selftest: no $YAKOGL_TOOLS"; exit 2; }

# mkrec REC MODE: a 29-row Pi 4 tree record. MODE: clean, fail (the first
# non-accepted case Fail), missing (the first non-accepted case without a
# result line), extra-ns (the first non-accepted case NotSupported). Prints
# the case it changed (nothing for clean).
mkrec() {
    python3 -I - "$1" "$2" "$REPO/tools/cts/pi4-full-tree.txt" "$REPO/tools/cts/gles2-mustpass.txt" \
        "$REPO/tools/cts/es2-accepted.txt" <<'EOF'
import fnmatch, os, re, sys
rec, mode, table, mustpass, accepted = sys.argv[1:]
def names(p):
    return [l.split("#", 1)[0].strip() for l in open(p, encoding="utf-8") if l.split("#", 1)[0].strip()]
rows, label = [], None
for l in open(table, encoding="utf-8"):
    m = re.match(r"#\s*image\s+(\S+):", l)
    if m:
        label = m.group(1)
    elif l.strip() and not l.startswith("#"):
        rows.append((label, l.strip(), l.strip().split(",")))
acc = names(accepted)
cases = {r[0]: [] for r in rows}
for c in names(mustpass):
    row = next(r for r in rows if any(fnmatch.fnmatchcase(c, p) for p in r[2]))
    st = "NotSupported" if any(fnmatch.fnmatchcase(c, p) for p in acc) else "Pass"
    cases[row[0]].append([st, c])
victim = None
if mode != "clean":
    for r in rows:
        for e in cases[r[0]]:
            if e[0] == "Pass":
                victim = e
                break
        if victim:
            break
    victim[0] = {"fail": "Fail", "missing": None, "extra-ns": "NotSupported"}[mode]
    print(victim[1])
os.makedirs(rec)
with open(os.path.join(rec, "tree.txt"), "w") as t:
    for lab, filt, _ in rows:
        t.write("%s\timages/deqp-%s.bin\t-\t%s\n" % (lab, lab, filt))
        d = os.path.join(rec, "20261130-1200-%s-abcd1234" % lab)
        os.makedirs(d)
        with open(os.path.join(d, "meta.txt"), "w") as m:
            m.write("board=pi4\nboot=uboot-tftp\nname=%s\nprobe=0\nback=1\nlost=3\nup=40\nt_reboot=100\nt_back=200\n" % lab)
        open(os.path.join(d, "INDEX.txt"), "w").close()
        got = [e for e in cases[lab] if e[0] is not None]
        n = {s: sum(1 for e in got if e[0] == s) for s in ("Pass", "Fail", "NotSupported")}
        with open(os.path.join(d, "console.txt"), "w") as c:
            c.write("12:00:00 deqp: case filter '%s'\n" % filt)
            for s, name in got:
                c.write("12:00:01 deqp: %s %s\n" % (s, name))
            c.write("12:00:09 deqp: done: %d passed, %d failed, %d not supported, 0 warnings, complete=1\n"
                    % (n["Pass"], n["Fail"], n["NotSupported"]))
            c.write("12:00:09 deqp: summary: %d cases begun, %d with a result, 0 without\n" % (len(got), len(got)))
EOF
}
# tally REC: board.sh pi4 tally with the default lists; sets out and rc
tally() { out=$("$B" pi4 tally "$1" 2>&1); rc=$?; }

echo "== 0. bash -n tools/board.sh; the table has 29 rows"
if o=$(bash -n "$B" 2>&1); then ok "bash -n tools/board.sh"; else bad "bash -n tools/board.sh"; echo "$o"; fi
rows=$(grep -vcE '^[[:space:]]*(#|$)' "$REPO/tools/cts/pi4-full-tree.txt")
want "pi4-full-tree.txt has 29 rows" '[ "$rows" = 29 ]' "$rows"

R=$D/records/pi4
echo "== 1. clean record"
mkrec "$R/20261130-1200-deqp-gles2-abcd1234" clean >/dev/null || { echo "pi4-tally-selftest: cannot build the records"; exit 2; }
tally "$R/20261130-1200-deqp-gles2-abcd1234"
want "clean: exit 0, Fail 0, NoResult 0, crashes 0, NotSupported 34, all accepted, stage1: PASS" \
    '[ "$rc" = 0 ] && grep -qx "Fail 0" <<<"$out" && grep -qx "NoResult 0" <<<"$out" && grep -qx "crashes 0" <<<"$out" &&
     grep -qx "NotSupported 34" <<<"$out" && grep -qx "NotSupported names: all in es2-accepted.txt" <<<"$out" &&
     grep -qx "stage1: PASS" <<<"$out"' "$out"
want "clean: the stage-1 block follows the per-run verdicts of all 29 rows" \
    '[ "$(grep -c "^board.sh pi4 " <<<"$out")" -ge 29 ] &&
     grep -q "^== stage 1 (tools/cts/es2-tree-gate.py; NotSupported against " <<<"$out"' "$out"

echo "== 2. one case Fail"
v=$(mkrec "$R/20261130-1300-deqp-gles2-abcd1234" fail)
tally "$R/20261130-1300-deqp-gles2-abcd1234"
want "Fail: exit 1, Fail 1 with the name, NoResult 0, NotSupported 34, stage1: FAIL" \
    '[ "$rc" = 1 ] && [ -n "$v" ] && grep -qx "Fail 1" <<<"$out" && grep -qxF "  Fail: $v" <<<"$out" &&
     grep -qx "NoResult 0" <<<"$out" && grep -qx "NotSupported 34" <<<"$out" && grep -q "^stage1: FAIL (" <<<"$out"' "$out"

echo "== 3. one case without a result line"
v=$(mkrec "$R/20261130-1400-deqp-gles2-abcd1234" missing)
tally "$R/20261130-1400-deqp-gles2-abcd1234"
want "missing case: exit 1, NoResult 1, Fail 0, stage1: FAIL naming NoResult 1" \
    '[ "$rc" = 1 ] && [ -n "$v" ] && grep -qx "NoResult 1" <<<"$out" && grep -qx "Fail 0" <<<"$out" &&
     grep -q "^stage1: FAIL (.*NoResult 1" <<<"$out"' "$out"

echo "== 4. one extra NotSupported"
v=$(mkrec "$R/20261130-1500-deqp-gles2-abcd1234" extra-ns)
tally "$R/20261130-1500-deqp-gles2-abcd1234"
want "extra NotSupported: exit 1, NotSupported 35, the unaccepted name, stage1: FAIL" \
    '[ "$rc" = 1 ] && [ -n "$v" ] && grep -qx "NotSupported 35" <<<"$out" &&
     grep -qxF "NotSupported names: not in es2-accepted.txt: $v" <<<"$out" && grep -q "^stage1: FAIL (" <<<"$out"' "$out"

echo "pi4-tally-selftest: $pass ok, $fail failed"
[ "$fail" = 0 ]
