#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/cts-selftest.sh
#
# Host-only checks of the tools/cts parsers. No board, no GPU, no network.
# Each check says what it feeds in and what it expects, so a failure can be
# read rather than guessed at.
#
# Checks 1-3 tested the wedge detectors of the Linux dEQP runner
# (cts-board-run.sh's fence-timeout pattern and exit-status escalation,
# cts-run.sh's one-case-failure recovery). Those scripts drove dEQP over
# /dev/pvrgpu and /dev/gcgpu, whose kernel modules are retired
# (driver/tools/pvrlab/README.md, driver/tools/gclab/README.md), so the
# checks went with them; they are in the history at 49058ba4. Check 16 keeps
# its number so old logs still read.
#
# Checks 23-25 gate tools that no other gate ran: 23 tree-diff-selftest.sh
# (tools/cts/tree-diff.py on its fixtures), 24 the licence audit's own fixture
# test (tools/license_audit.py --self-test, tools/testdata/license_audit/),
# 25 the audit over the repository (fails on missing-spdx, unknown-id and the
# mismatch classes: a new file needs an SPDX line or an allowlist row,
# docs/release/license-audit.md).
# Checks 40, 43 and 44 gate the NanoPC-T6 dEQP-GLES2 tools: 40 the tally
# self-test (mali-deqp-tally-selftest.sh, its own pinned count), 43 the e2e
# self-test (mali-deqp-e2e-selftest.sh, count floor, no FAIL or XFAIL), 44
# the mali-gles2-tree.txt coverage of gles2-mustpass.txt (each case once).
# Checks 46-52 run the rest of its self-tests, each with a count floor and
# no FAIL or XFAIL: 46 mali-slice-redact-selftest.sh, 47
# mali-slice-readme-selftest.sh, 48 mali-rerun-tree-selftest.sh, 49
# mali-rerun-e2e-selftest.sh, 50 mali-fail-triage-selftest.sh, 51
# mali-deqp-build-selftest.sh, 52 mali-family-tree-selftest.sh.
# Checks 53-56 run the Pi 4 GLES3 session tools' self-tests (31 and 41-42
# already run gles3-notpass.py, check-pi4-gles3-log.py and the acceptance
# self-test): 53 pi4-console-scan.py, 54 pi4-session-readme.py, 55
# pi4-gles3-preflight-selftest.sh, 56 pi4-session-tally-selftest.sh. None of
# them reads DEQP_WORK, ZEPHYR_WS or the board environment.
# Check 57 keeps the licence audit's --fail-on class list equal in its three
# written copies (tools/check.sh's licence row, check 25 above, checklist
# row 7's Evidence command) and requires undecided in it.
# Check 59 runs gles3-rerun-rows.py (the TREE_ROWS of the AM62P GLES3 tree
# that hold a case glob or a not-pass family) on a synthetic tree, mustpass
# list, not-pass list and rule file.
# Check 63 runs glmark2-log-check-selftest.sh (the layout and redaction checker
# of a glmark2 board-session log directory), with a count floor.
# Check 65 runs readme-glmark2-check-selftest.sh (readme-glmark2-check.py's
# --scenes, --verdicts, --status, --checklist and --roadmap on
# testdata/readme-glmark2-scenes/), by exit status. Check 66 runs the
# WEBSITE_GLMARK2_DIR mode of tools/website-check.sh on
# testdata/website-glmark2/: match exits 0, mismatch exits 1 naming the figure,
# absent exits 0 with a "skipped" note; each fixture must give its own status.
# Check 67 runs one-commit-rehearsal-selftest.sh (one-commit-docs.py on three
# synthetic records and a copy of the six doc files, then both checkers).
# Check 68 runs common-row.py --self-test (the tool that prints the RESULTS.md
# 'Common set' row, the README table cell and the website/data.js fields from
# one board's common record), by exit status.
# Check 72 runs common-images-fw-blob-selftest.sh (common-images.sh's AM62P
# firmware-header step from PVR_FW_BLOB), by exit status.
# Checks 73 and 74 run the plan #413 one-commit glmark2 selftests, by exit
# status: 73 glmark2-one-commit-acceptance-selftest.sh (the six acceptance
# checks on the fake trees of testdata/glmark2-one-commit-acceptance/), 74
# glmark2-one-commit-issues-selftest.sh (the #1196, #1209, #15, #17 and #1606
# texts from synthetic records against their .expected files).
# Check 77 runs board-stage-dated-selftest.sh (board-stage.sh's dated_record:
# the dated, citable twin of a common record directory), by exit status.
set -u

HERE=$(dirname "$0")
fail=0
ok()  { printf '  ok    %s\n' "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }

echo
# ---- 16: cts-refusals.py parses the message format with a token ------------
#
# The format changed under this tool once (fc88b41 added `'<tok>' :`) and the
# tool went silently EMPTY rather than failing, because dEQP escapes the
# token's quotes as `&apos;` and the pattern stopped at `&`. A sweep run on
# that would have cost 40 minutes of board time and produced one nameless row.
# This uses the fixtures in testdata/refusals/ (its own directory: a .qpa of
# another tool's fixtures must not move these counts) rather than the `check`
# helper above, which compares a decide() verdict and takes different arguments.
echo
echo "== 16. cts-refusals.py on the tokened format (testdata/refusals)"
rout=$(python3 "$HERE/cts-refusals.py" --cases 1 "$HERE/testdata/refusals" 2>&1)
for want in "assignment to this is not lowered yet" \
            "the code generator refused this fragment shader: Select(OutOfScratch)" \
            "on cases dEQP FAILED (real gaps)        : 4" \
            "on cases dEQP NOT SUPPORTED (excused)   : 1" \
            "on cases dEQP PASSED (correct refusals) : 1" \
            "Usc(Record(MatrixAttrib { index: 0 }))" \
            "no implicit conversion in GLSL ES 1.00"; do
    case "$rout" in
        *"$want"*) ok   "refusals: reports \"$want\"" ;;
        *)         bad  "refusals: MISSING \"$want\"" ;;
    esac
done
# the per-construct split: one message, two tokens
if printf '%s\n' "$rout" | grep -qE '^ +1 +\.$' &&
   printf '%s\n' "$rout" | grep -qE '^ +1 +\[\]$'; then
    ok  "refusals: splits one message by construct (. and [])"
else
    bad "refusals: did NOT split by construct -- the token was lost again"
fi

echo
# ---- 17: check-deqp-images.py --config on fixture .config files ------------
#
# The dEQP image builders (am62p-deqp-images.sh, pi4-deqp-images.sh,
# imx8mp-deqp-build.sh) run check-deqp-images.py --config on the
# zephyr/.config each build writes and mark an image that fails it
# (rc=not-conformance). That post-build check had never run: the workers
# have no Zephyr build. These fixtures are resolved configurations in the
# form a build writes them -- CONFIG_X=value lines, a disabled bool as
# "# CONFIG_X is not set", ints and strings always present -- one good per
# board plus the ms4 image, and one bad per rule --config enforces. A bad
# fixture must fail with a message naming the offending symbol, so a real
# board failure reads as the config line that caused it.
echo
echo "== 17. check-deqp-images.py --config on fixture .config files (testdata/deqp-config)"
CONF_DIR=$HERE/testdata/deqp-config
conf_ok() { # <fixture> [extra args]: the resolved config must pass the check
    local f=$1; shift
    if cout=$(python3 "$HERE/check-deqp-images.py" --config "$CONF_DIR/$f" "$@" 2>&1); then
        ok "config $f: a conformance image passes"
    else
        bad "config $f: should pass; the check said: $cout"
    fi
}
conf_bad() { # <fixture> <symbol> [extra args]: must fail, naming the symbol
    local f=$1 sym=$2; shift 2
    cout=$(python3 "$HERE/check-deqp-images.py" --config "$CONF_DIR/$f" "$@" 2>&1)
    if [ $? -eq 0 ]; then
        bad "config $f: should FAIL, but the check passed it"
    elif printf '%s\n' "$cout" | grep -q "$sym"; then
        ok "config $f: refused, the message names $sym"
    else
        bad "config $f: failed but did not name $sym; said: $cout"
    fi
}
conf_ok  am62p-sweep.config
conf_ok  am62p-ms4.config --ms4
conf_ok  imx8mp-sweep.config
conf_ok  pi4-sweep.config
conf_bad bad-compiler-missing.config YAKOGL_SHADERC_ONLINE
conf_bad bad-shaderc-offline.config YAKOGL_SHADERC_OFFLINE
conf_bad bad-precompiled-only.config YAKOGL_SHADERC_PRECOMPILED_ONLY
conf_bad bad-precompiled-tier.config YAKOGL_PRECOMPILED_SHADERS
conf_bad bad-report-es3.config YAKOGL_REPORT_ES2
conf_bad bad-gles3-report.config DEQP_REPORT_ES2
conf_ok  am62p-gles3.config --gles3
conf_bad bad-gles3-report.config YAKOGL_REPORT_ES2 --gles3
conf_bad am62p-sweep.config YAKOGL_REPORT_ES2 --gles3
conf_bad bad-sweep-ms4-name.config DEQP_GL_CONFIG_NAME
conf_bad bad-ms4-name-missing.config DEQP_GL_CONFIG_NAME --ms4
# the dEQP-GLES3 image (pi4-deqp-images.sh DEQP_MODULE=gles3 checks with
# --gles3): both REPORT_ES2 symbols off passes there and fails the GLES2 rule;
# a GLES2 sweep image judged as GLES3 fails naming REPORT_ES2
conf_ok  pi4-gles3-sweep.config --gles3
conf_bad pi4-gles3-sweep.config YAKOGL_REPORT_ES2
conf_bad pi4-sweep.config REPORT_ES2 --gles3

echo
# ---- 19: check-gles3-tree.py: every GLES3 mustpass case once per table -------
#
# The dEQP-GLES3 tables (am62p-gles3-tree.txt, pi4-gles3-tree.txt,
# imx8mp-gles3-tree.txt) are split by hand to fit each board's watchdog
# window, and a split by hand drops or doubles a case easily (RESULTS.md 1r
# split its line 19 into 19a-19g and named 3D lists). The checker's self-test
# covers its rules; the three tables must then each select the 42,810 cases of
# gles3-mustpass.txt exactly once (the same three check-deqp-images.py's repo
# rule 6 reads).
echo
echo "== 19. check-gles3-tree.py: self-test, then the GLES3 tables against gles3-mustpass.txt"
if python3 -I "$HERE/check-gles3-tree.py" --self-test > /dev/null 2>&1; then
    ok "check-gles3-tree.py --self-test"
else
    bad "check-gles3-tree.py --self-test failed: $(python3 -I "$HERE/check-gles3-tree.py" --self-test 2>&1 | grep FAIL)"
fi
for t in am62p-gles3-tree.txt pi4-gles3-tree.txt imx8mp-gles3-tree.txt; do
    gout=$(python3 -I "$HERE/check-gles3-tree.py" "$HERE/$t" 2>&1)
    grc=$?
    gline=$(printf '%s\n' "$gout" | grep '^check-gles3-tree: ')
    if [ "$grc" -eq 0 ] && printf '%s\n' "$gline" | grep -q ' 42810 matched once, 0 not matched, 0 matched more than once, 0 empty images$'; then
        ok "$t: ${gline#check-gles3-tree: }"
    else
        bad "$t: rc $grc; $(printf '%s\n' "$gout" | grep -E 'FAIL|^check-gles3-tree: ' | head -3 | paste -sd';' -)"
    fi
done

# 20. tools/cts/images-selftest.sh: am62p-deqp-images.sh and
# imx8mp-gltest-build.sh against a fake west in a scratch layout (TREE_ROWS,
# a failed or image-less build, the WDOG self-arm flag, refused arguments),
# pi4-deqp-images.sh against a fake cmake/ninja (the gles2 dry run and
# build exactly as before, the gles3 path's three arguments and --gles3
# check, the stage 1 check), t6-deqp-images.sh (the same builder for
# nanopc_t6: the dry run over mali-gles2-tree.txt, the firmware header check,
# its cmake arguments), imx95-deqp-images.sh (the same for the Verdin
# iMX95, its own build string), pi5-deqp-images.sh (the same for rpi_5: the
# dry run over pi5-full-tree.txt, -Werror, no firmware header), needed_deps
# against what the builders read, and board-stage.sh x2 gles3 (its deps, its
# dry run, the sets still refused).
# Its count of passed checks has a floor, so a selftest that stops checking
# reads as a failure here, not as a pass. A floor, not an exact count: a new
# check in images-selftest.sh needs no edit here (the exact count made that a
# red row: pull request #1838, and four pull requests on 2026-12-03). Raise a
# floor when you like; it never has to move for a pull request to pass. The
# other *_SELFTEST_CHECKS below are floors in the same way.
IMAGES_SELFTEST_CHECKS=270
echo
echo "== 20. images-selftest.sh: the image builders against a fake west"
iout=$("$HERE/images-selftest.sh" 2>&1)
irc=$?
iok=$(printf '%s\n' "$iout" | grep -c '^  ok ')
if [ "$irc" -eq 0 ] && [ "$iok" -ge "$IMAGES_SELFTEST_CHECKS" ]; then
    ok "images-selftest.sh: $iok checks passed"
else
    bad "images-selftest.sh: rc $irc, $iok ok, at least $IMAGES_SELFTEST_CHECKS wanted; $(printf '%s\n' "$iout" | grep 'FAIL' | head -3 | paste -sd';' -)"
fi

# 20b. tools/cts/deps-selftest.sh: deps.toml and deps-env.sh (--check, the
# board sets, --present, --packages, --build / --build-missing against a fake
# deps.toml in a scratch layout, the MALI_CSFFW entry's build on a stand-in download,
# the retry of a cut download, the nanopc_t6 set's MALI_DEQP_TOOLCHAIN, the
# MP2_QEMU entry's --check line and pinned sources, and the HOST_DEQP_CTS
# entry's board sets, pin and target patch, the two dEQP-GLES2 corpora of the
# V3D 7.1 corpus rows, the MESA_ETNA_TREE note line of --check, the same
# text with and without a tree). Its count has a floor like images-selftest's.
DEPS_SELFTEST_CHECKS=80
echo
echo "== 20b. deps-selftest.sh: deps.toml, deps-env.sh --check / --build"
dout=$("$HERE/deps-selftest.sh" 2>&1)
drc=$?
dok=$(printf '%s\n' "$dout" | grep -c '^  ok ')
if [ "$drc" -eq 0 ] && [ "$dok" -ge "$DEPS_SELFTEST_CHECKS" ]; then
    ok "deps-selftest.sh: $dok checks passed"
else
    bad "deps-selftest.sh: rc $drc, $dok ok, at least $DEPS_SELFTEST_CHECKS wanted; $(printf '%s\n' "$dout" | grep 'FAIL' | head -3 | paste -sd';' -)"
fi

# 20c. tools/cts/t6-deqp-run-selftest.sh: t6-deqp-images.sh --run, the
# NanoPC-T6 whole-tree runner, on a fake console (canned board lines through
# t6-console-pty.py's pty) and a fake board.sh: unattended by default (T6_HAND
# the legacy attended mode), the console from T6_CONSOLE_CMD or the lease's variables (never
# printed), an unattended hang stopping the tree with INCOMPLETE.txt (row,
# reason, rows left, resume command), the resume, a busy console named. Its
# count has a floor like images-selftest's.
T6_RUN_SELFTEST_CHECKS=29
echo
echo "== 20c. t6-deqp-run-selftest.sh: the T6 tree runner on a fake console"
t6r_out=$(bash "$HERE/t6-deqp-run-selftest.sh" 2>&1)
t6r_rc=$?
t6r_ok=$(printf '%s\n' "$t6r_out" | grep -c '^ok ')
if [ "$t6r_rc" -eq 0 ] && [ "$t6r_ok" -ge "$T6_RUN_SELFTEST_CHECKS" ]; then
    ok "t6-deqp-run-selftest.sh: $t6r_ok checks passed"
else
    bad "t6-deqp-run-selftest.sh: rc $t6r_rc, $t6r_ok ok, at least $T6_RUN_SELFTEST_CHECKS wanted; $(printf '%s\n' "$t6r_out" | grep '^FAIL' | head -3 | paste -sd';' -)"
fi

# 20d. tools/cts/t6-console-row-selftest.sh: the unattended T6 tree run's
# console handling without a board: t6-console-row.py on synthetic console
# transcripts (pass, a cut pass, reset by a WDT0 feed stop, a fatal error or
# U-Boot starting again, hang, running and the row timeout, noboot), then
# t6-deqp-images.sh --run with no T6_HAND over a fake board.sh whose rows pass,
# reset and never end: the row timeout stops the stuck row (rc 5, the console
# kept, recorded incomplete), console-rows.tsv, the resume. Count floor.
T6_ROW_SELFTEST_CHECKS=32
echo
echo "== 20d. t6-console-row-selftest.sh: the T6 unattended run's console parse (pass, reset, timeout)"
t6c_out=$(bash "$HERE/t6-console-row-selftest.sh" 2>&1)
t6c_rc=$?
t6c_ok=$(printf '%s\n' "$t6c_out" | grep -c '^ok ')
if [ "$t6c_rc" -eq 0 ] && [ "$t6c_ok" -ge "$T6_ROW_SELFTEST_CHECKS" ]; then
    ok "t6-console-row-selftest.sh: $t6c_ok checks passed"
else
    bad "t6-console-row-selftest.sh: rc $t6c_rc, $t6c_ok ok, at least $T6_ROW_SELFTEST_CHECKS wanted; $(printf '%s\n' "$t6c_out" | grep '^FAIL' | head -3 | paste -sd';' -)"
fi

# ---- 21: cts-summary.py --by-message tallies failures by their detail -------
#
# host-deqp-run.sh writes this tally into every run's summary.txt, and
# ab43a20c5:tools/cts/log/es3-host-run.md maps it onto RESULTS.md 1r's per-message table. The
# fixture (testdata/by-message.qpa, a batch log as deqp writes it) holds one
# Pass and three Fail: two whose details differ only in the shader line
# `0:<n>:`, which must fold into one row, and one other. cts-summary.py reads
# .qpa with the CTS's own log parser, so this needs a VK-GL-CTS checkout
# ($CTS) and is skipped without one.
echo
echo "== 21. cts-summary.py --by-message (testdata/by-message.qpa)"
if [ -f "${CTS:-$HOME/com/github/KhronosGroup/VK-GL-CTS}/scripts/log/log_parser.py" ]; then
    sout=$(python3 "$HERE/cts-summary.py" --by-message 5 --list-failures 0 \
        "$HERE/testdata/by-message.qpa" 2>&1)
    for want in "failures by message (2 distinct, 3 cases):" \
                "       2  Compile failed: 0:N: not lowered yet" \
                "       1  Got invalid error"; do
        case "$sout" in
            *"$want"*) ok   "by-message: reports \"$want\"" ;;
            *)         bad  "by-message: MISSING \"$want\"" ;;
        esac
    done
else
    echo "  skip  no VK-GL-CTS log parser under \$CTS"
fi

echo
# ---- 22: common-tally.py judges the GM row per scene (testdata/glmark2-*) ----
#
# A GLMARK2 record says how many scenes ran, not whether they drew right:
# terrain's "GL error 0x502 in glGenerateMipmap", refract's refused
# depth-pass draw and the Pi 4's "out of GPU memory" lines all sat under a
# green record (tools/cts/RESULTS.md). The tally reads the GM run's
# console.txt, gives each such line to its scene, and makes the cell amber.
# Two Pi 4 GM run directories are built in a scratch directory from the
# fixtures, with the round-3 record (183, 33/0/0, pass): the Pi 4
# out-of-memory console as the earlier run, the terrain console as the new
# one. The row and the --prev diff must name the scenes; the exit stays 0
# (amber is a cell, the verdict is done).
echo
echo "== 22. common-tally.py: the GM row per scene, and its --prev diff (testdata/glmark2-*)"
gmtmp=$(mktemp -d)
gm_dir() { # <fixture> <subdir>: a Pi 4 GM run directory whose console is the fixture and the record
    local d=$gmtmp/$2/20261004-1520-GM-d0932b24
    mkdir -p "$d"
    printf 'board=pi4\nboot=tryboot\nname=glmark2\nprobe=0\nimage=zephyr.bin\nimage_sha256=d0932b243a844247\nimage_build=YAKOGL_SAMPLE_TREE=42bd90ff\nt_reboot=100\nt_back=417\nback=1\n' > "$d/meta.txt"
    { cat "$HERE/testdata/glmark2-$1.txt"; echo "15:47:01 yk-record: 594b1201 fc3f00b7 2184003f 03200258"; } > "$d/console.txt"
    echo "$d"
}
gm_prev=$(gm_dir pi4-oom prev)
gm_now=$(gm_dir terrain-0x502 now)
gout=$(python3 "$HERE/common-tally.py" pi4 --row "GM=$gm_now" --prev-row "GM=$gm_prev" 2>&1)
grc=$?
rm -rf "$gmtmp"
for want in "GM glmark2 rc=0 verdict=done result=record:GLMARK2" \
            "glmark2 cell amber; scenes in the console 2, clean 1, with known-bad lines 1" \
            "scene [terrain] <default>: amber, 17 lines (gl-error 16, incomplete-texture 1)" \
            "scene [terrain] <default>: gl-error 0 -> 16, incomplete-texture 0 -> 1, tiled-copy 2 -> 0" \
            "scene [refract] <default>: out-of-memory 1 -> 0, tiled-copy 3 -> 0"; do
    case "$gout" in
        *"$want"*) ok   "GM row: reports \"$want\"" ;;
        *)         bad  "GM row: MISSING \"$want\"" ;;
    esac
done
if [ "$grc" -eq 0 ]; then
    ok "GM row: exit 0 (amber is the cell; the verdict is done)"
else
    bad "GM row: exit $grc, expected 0"
fi

# The remark "no glmark2-mem lines" belongs to a console without any. The sample prints
# "glmark2-mem: entry N before setup|end: ..." (no scene name): that console gets no remark,
# the refract console (no glmark2-mem line at all) keeps it.
echo
echo "== 22a. common-tally.py: the no-glmark2-mem remark only on a console without the lines"
gmtmp=$(mktemp -d)
for fx in mem-nameless refract-refused; do
    d=$gmtmp/$fx/20261004-1520-GM-d0932b24
    mkdir -p "$d"
    printf 'board=pi4\nboot=tryboot\nname=glmark2\nprobe=0\nimage=zephyr.bin\nimage_sha256=d0932b243a844247\nimage_build=YAKOGL_SAMPLE_TREE=42bd90ff\nt_reboot=100\nt_back=417\nback=1\n' > "$d/meta.txt"
    { cat "$HERE/testdata/glmark2-$fx.txt"; echo "15:47:01 yk-record: 594b1201 fc3f00b7 2184003f 03200258"; } > "$d/console.txt"
done
mout=$(python3 "$HERE/common-tally.py" pi4 --row "GM=$gmtmp/mem-nameless/20261004-1520-GM-d0932b24" 2>&1)
rout=$(python3 "$HERE/common-tally.py" pi4 --row "GM=$gmtmp/refract-refused/20261004-1520-GM-d0932b24" 2>&1)
rm -rf "$gmtmp"
case "$mout" in
    *"scenes in the console 2, clean 1, with known-bad lines 1"*) ok "GM row, glmark2-mem lines without a scene name: both scenes read" ;;
    *) bad "GM row, glmark2-mem lines without a scene name: scenes not read" ;;
esac
case "$mout" in
    *"no glmark2-mem lines"*) bad "GM row: the remark \"no glmark2-mem lines\" on a console that has them" ;;
    *) ok "GM row: no \"no glmark2-mem lines\" remark on a console that has them" ;;
esac
case "$rout" in
    *"(no glmark2-mem lines: "*) ok "GM row: the remark stays on a console without glmark2-mem lines" ;;
    *) bad "GM row: the remark is MISSING on a console without glmark2-mem lines" ;;
esac

echo
# ---- 22b: common-tally.py --gm-table and --gm-diff (ms per frame per scene) ----
#
# Speed is read per scene in ms per frame (1000 / FPS) from same-board glmark2
# runs. The table pins the ms column, the gl-call time and the "end waited"
# count on the existing clean console; the diff pins the delta in ms and %,
# the 5% mark, a scene with no FPS or in one run only, and both scores on the
# two synthetic runs testdata/glmark2-speed-{a,b}.txt.
echo "== 22b. common-tally.py --gm-table / --gm-diff (testdata/glmark2-speed-*)"
tout=$(python3 "$HERE/common-tally.py" --gm-table "$HERE/testdata/glmark2-clean.txt" 2>&1)
for want in "[terrain] <default>                                 6    166.67     9.12  61 of 61" \
            "[conditionals] fragment-steps=0:vertex-steps=0     58     17.24     0.61  581 of 581" \
            "score 183; 5 scenes, 5 with an FPS, 492.35 ms/frame summed (5 from FrameTime, 0 from 1000/FPS)"; do
    case "$tout" in
        *"$want"*) ok   "gm-table: reports \"$want\"" ;;
        *)         bad  "gm-table: MISSING \"$want\"" ;;
    esac
done
dout=$(python3 "$HERE/common-tally.py" --gm-diff "$HERE/testdata/glmark2-speed-a.txt" \
       "$HERE/testdata/glmark2-speed-b.txt" 2>&1)
for want in "[build] <default>          10.00      9.80     -0.20    -2.0%" \
            "[shadow] <default>         50.00     40.00    -10.00   -20.0%  *" \
            "[terrain] <default>       125.00    125.00     +0.00    +0.0%" \
            "[refract] <default>            -    100.00         -        -  no FPS" \
            "[jellyfish] <default>          -     25.00         -        -  only in B" \
            "scenes moved by more than 5%: 1 of 5 (marked *)" \
            "score A 150, B 160 (+6.7%)"; do
    case "$dout" in
        *"$want"*) ok   "gm-diff: reports \"$want\"" ;;
        *)         bad  "gm-diff: MISSING \"$want\"" ;;
    esac
done
if printf '%s\n' "$dout" | grep -F '[build] <default>' | grep -qF '*'; then
    bad "gm-diff: a 2% move was marked"
else
    ok "gm-diff: a 2% move is not marked"
fi
# The same on a console shaped like a real one (testdata/glmark2-speed-late-{a,b}.txt): upstream
# prints "<info>:" when a scene starts and " FPS: n FrameTime: x ms" when it ends, so the driver's
# own lines and GL errors land between and the result line carries no scene. The five scenes the
# parser lost at e9f562d8 (use-vbo=false, gouraud, blinn-phong-inf, terrain, shadow) are in it;
# refract has FPS 3 and FrameTime 403.8, jellyfish an FPS and no FrameTime.
ldout=$(python3 "$HERE/common-tally.py" --gm-diff "$HERE/testdata/glmark2-speed-late-a.txt" \
        "$HERE/testdata/glmark2-speed-late-b.txt" 2>&1)
for want in "[build] use-vbo=false                   6.38      6.25     -0.13    -2.0%" \
            "[shading] shading=gouraud               4.41      4.00     -0.41    -9.3%  *" \
            "[shading] shading=blinn-phong-inf       4.58      4.58     +0.00    +0.0%" \
            "[terrain] <default>                   181.65    125.00    -56.65   -31.2%  *" \
            "[shadow] <default>                    175.74     50.00   -125.74   -71.5%  *" \
            "[refract] <default>                   403.80    200.00   -203.80   -50.5%  *" \
            "[jellyfish] <default>                  50.00     40.00    -10.00   -20.0%  * (A: 1000/FPS) (B: 1000/FPS)" \
            "[ideas] speed=duration                     -         -         -        -  no FPS" \
            "scenes moved by more than 5%: 5 of 9 (marked *)" \
            "ms/frame: A 7 from FrameTime, 1 from 1000/FPS; B 7 from FrameTime, 1 from 1000/FPS"; do
    case "$ldout" in
        *"$want"*) ok   "gm-diff late FPS: reports \"$want\"" ;;
        *)         bad  "gm-diff late FPS: MISSING \"$want\"" ;;
    esac
done
ltout=$(python3 "$HERE/common-tally.py" --gm-table "$HERE/testdata/glmark2-speed-late-a.txt" 2>&1)
for want in "[refract] <default>                    3    403.80   390.00  30 of 30    FrameTime" \
            "[jellyfish] <default>                 20     50.00        -  -           1000/FPS" \
            "score 150; 9 scenes, 8 with an FPS, 830.19 ms/frame summed (7 from FrameTime, 1 from 1000/FPS)"; do
    case "$ltout" in
        *"$want"*) ok   "gm-table late FPS: reports \"$want\"" ;;
        *)         bad  "gm-table late FPS: MISSING \"$want\"" ;;
    esac
done
python3 "$HERE/common-tally.py" --gm-table "$HERE/testdata/README.md" >/dev/null 2>&1
if [ $? -eq 2 ]; then
    ok "gm-table: a file without scene lines is a usage error (exit 2)"
else
    bad "gm-table: a file without scene lines did not exit 2"
fi

# Rare shapes of the console: a header with driver text glued to it and no glmark2-mem /
# glmark2-frame line (the options are read in full, up to the first text that is no option); one
# scene run twice before its frame line arrives (each frame line goes to its own run); a run that
# set up failed before the run with an FPS (a failed run prints no frame line, so the line goes
# to the run with an FPS).
echo
echo "== 22b2. common-tally.py --gm-table: a glued header, a scene run twice, a failed run first"
b2_cases=(glued-header:"[build] use-vbo=false:interleave=true    157      6.38"
          glued-header:"[shading] shading=gouraud                227      4.41"
          twice-before-frame:"[build] use-vbo=false       157      6.38     2.73  1 of 1568"
          twice-before-frame:"[build] use-vbo=false #2    100     10.00     9.00  7 of 1000"
          failed-then-fps:"[build] use-vbo=false #2    157      6.38     2.73  1 of 1568")
for case in "${b2_cases[@]}"; do
    f=${case%%:*}; want=${case#*:}
    gout=$(python3 "$HERE/common-tally.py" --gm-table "$HERE/testdata/glmark2-$f.txt" 2>&1)
    case "$gout" in
        *"$want"*) ok  "gm-table $f: reports \"$want\"" ;;
        *)         bad "gm-table $f: MISSING \"$want\"" ;;
    esac
done

echo
# ---- 22c: common-tally.py judges the glmark2 pictures (testdata/glmark2-picture-*) ----
#
# The "glmark2-picture:" lines are compared per scene with a committed reference
# table (glmark2-pictures.txt, a column per board). The fixtures are judged
# against testdata/glmark2-pictures-test.txt (a pi4 column of three scenes):
# match (a probe 3 levels off, crc16 differs: still a match), mismatch
# (terrain's centre probe and mean), all-black (shadow) and absent (terrain's
# readback failed), through a Pi 4 GM run directory (the cell) and
# --gm-pictures; a board with no column (am62p) has no reference. The
# production table must have its host column of the 33 default scenes.
echo
echo "== 22c. common-tally.py: the glmark2 pictures against the reference table (testdata/glmark2-picture-*)"
pictab="$HERE/testdata/glmark2-pictures-test.txt"
pictmp=$(mktemp -d)
pic_dir() { # <fixture>: a Pi 4 GM run directory whose console is the fixture and the round-3 record
    local d=$pictmp/$1/20261004-1520-GM-d0932b24
    mkdir -p "$d"
    printf 'board=pi4\nboot=tryboot\nname=glmark2\nprobe=0\nimage=zephyr.bin\nimage_sha256=d0932b243a844247\nimage_build=YAKOGL_SAMPLE_TREE=42bd90ff\nt_reboot=100\nt_back=417\nback=1\n' > "$d/meta.txt"
    { cat "$HERE/testdata/glmark2-picture-$1.txt"; echo "15:47:01 yk-record: 594b1201 fc3f00b7 2184003f 03200258"; } > "$d/console.txt"
    echo "$d"
}
pic_row() { # <fixture>: the pi4 row output against the test table
    COMMON_TALLY_PICTURES="$pictab" python3 "$HERE/common-tally.py" pi4 --row "GM=$(pic_dir "$1")" 2>&1
}
pic_expect() { # <name> <output> <wanted line>...
    local name=$1 out=$2 want
    shift 2
    for want in "$@"; do
        case "$out" in
            *"$want"*) ok   "pictures $name: reports \"$want\"" ;;
            *)         bad  "pictures $name: MISSING \"$want\"" ;;
        esac
    done
}
pic_expect match "$(pic_row match)" \
    "glmark2 cell green; scenes in the console 3" \
    "glmark2 pictures against column pi4: 3 scenes, match 3" \
    "scene [terrain] <default>: picture match (crc16 4321, reference 1234)"
pic_expect mismatch "$(pic_row mismatch)" \
    "glmark2 cell amber; scenes in the console 3" \
    "glmark2 pictures against column pi4: 3 scenes, match 2, mismatch 1" \
    "scene [terrain] <default>: picture mismatch (probe c 7a2020 vs 7a9ec0 (off 160); mean 90 60 50 vs 90 120 100 (off 60))"
pic_expect all-black "$(pic_row black)" \
    "glmark2 cell failed; scenes in the console 3" \
    "glmark2 pictures against column pi4: 3 scenes, match 2, black 1" \
    "scene [shadow] <default>: picture black (all black, the reference is not)"
pic_expect absent "$(pic_row absent)" \
    "glmark2 cell amber; scenes in the console 3" \
    "scene [terrain] <default>: picture absent (the readback failed)"
# a value that does not parse (one extra character) is unreadable with its raw text; only a literal
# "absent ..." line is absent
pic_expect unreadable "$(pic_row unreadable)" \
    "glmark2 cell amber; scenes in the console 3" \
    "glmark2 pictures against column pi4: 3 scenes, match 1, absent 1, unreadable 1" \
    "scene [terrain] <default>: picture unreadable (does not parse: 800x600; probes c 7a9ec0ff, tl 5f8fd0ff," \
    "scene [shadow] <default>: picture absent (the readback failed)"
# a mismatch is the cell; the verdict stays done, so the row exits 0 (--gm-pictures exits 1)
COMMON_TALLY_PICTURES="$pictab" python3 "$HERE/common-tally.py" pi4 --row "GM=$(pic_dir mismatch)" >/dev/null 2>&1
if [ $? -eq 0 ]; then
    ok "pictures mismatch: the row exits 0 (amber is the cell; the verdict is done)"
else
    bad "pictures mismatch: the row did not exit 0"
fi
python3 "$HERE/common-tally.py" --gm-pictures "$HERE/testdata/glmark2-picture-match.txt" pi4 --table "$pictab" >/dev/null 2>&1
mrc=$?
python3 "$HERE/common-tally.py" --gm-pictures "$HERE/testdata/glmark2-picture-mismatch.txt" pi4 --table "$pictab" >/dev/null 2>&1
xrc=$?
if [ "$mrc" -eq 0 ] && [ "$xrc" -eq 1 ]; then
    ok "--gm-pictures: exit 0 on a match, 1 on a mismatch"
else
    bad "--gm-pictures: exit $mrc on a match (want 0), $xrc on a mismatch (want 1)"
fi
nref=$(python3 "$HERE/common-tally.py" --gm-pictures "$HERE/testdata/glmark2-picture-match.txt" am62p --table "$pictab" 2>&1)
pic_expect no-reference "$nref" \
    "glmark2 pictures against column am62p: 3 scenes, match 0, no-reference 3" \
    "scene [jellyfish] <default>: picture no reference"
rm -rf "$pictmp"
# --gm-picture-lines prints a console as table lines, with the console's own text
plines=$(python3 "$HERE/common-tally.py" --gm-picture-lines "$HERE/testdata/glmark2-picture-match.txt" pi4 2>/dev/null | grep -c '^pi4 | \[')
if [ "$plines" -eq 3 ]; then
    ok "--gm-picture-lines: 3 table lines for the pi4 column"
else
    bad "--gm-picture-lines: $plines line(s), want 3"
fi
hostn=$(grep -c '^host | ' "$HERE/glmark2-pictures.txt")
if [ "$hostn" -eq 33 ]; then
    ok "glmark2-pictures.txt: a host column of 33 scenes (the parse is checked by --self-test)"
else
    bad "glmark2-pictures.txt: host column has $hostn line(s), want 33"
fi

# ---- 22d: common-tally.py reads glmark2-pages.txt on the i.MX8MP (testdata/imx8mp-pages) ----
#
# The i.MX8MP has no console: `tools/board.sh imx8mp gm-lines <outdir>` decodes the page records
# into <outdir>/glmark2-pages.txt (driver/docs/glmark2.md, "Per scene without a console").
# testdata/imx8mp-pages/glmark2-pages.txt is that decoder's output on the 18 synthetic page runs of
# driver/rust/tests/gm-record/runs (tools/board_selftest.sh and the record tests pin it); the
# GM run directory beside it is a synthetic record. Checked: the GM row's speed and picture
# verdicts, what the record drops shown as "not in record" (no failure), and the table, diff
# and picture modes taking the file.
echo
echo "== 22d. common-tally.py: the i.MX8MP GM row from glmark2-pages.txt (testdata/imx8mp-pages)"
pg="$HERE/testdata/imx8mp-pages"
pgout=$(python3 "$HERE/common-tally.py" imx8mp "$pg" 2>&1)
pg_expect() { # <name> <output> <wanted text>...
    local name=$1 out=$2 want
    shift 2
    for want in "$@"; do
        case "$out" in
            *"$want"*) ok   "pages $name: reports \"$want\"" ;;
            *)         bad  "pages $name: MISSING \"$want\"" ;;
        esac
    done
}
pg_expect row "$pgout" \
    "glmark2 cell amber; scenes in glmark2-pages.txt 30, with an FPS 28, 515.67 ms/frame summed" \
    "not in record: FrameTime, the gl / swap / show / frame means, the glmark2-mem lines, the GL error lines" \
    "glmark2 pictures against column imx8mp: 4 scenes, match 0, mismatch 2, absent 1, not-in-record 1" \
    "scene [terrain] <default>: picture mismatch (probe c 6080a0 vs " \
    "scene [jellyfish] <default>: picture absent (the readback failed)" \
    "scene [conditionals] fragment-steps=0:vertex-steps=0: picture not in record (page P0 of scene 25 missing)"
# a missing page is no failure: the row stays verdict done and exits 0 (a mismatch is only the cell)
case "$pgout" in
    *"rows 1, with a run 1, without 0; verdict done 1, other 0"*) ok "pages row: verdict done" ;;
    *) bad "pages row: verdict done 1 missing" ;;
esac
pgtab=$(python3 "$HERE/common-tally.py" --gm-table "$pg/glmark2-pages.txt" 2>&1)
pg_expect table "$pgtab" \
    "[terrain] <default>" \
    "score not in record; 30 scenes, 28 with an FPS, 515.67 ms/frame summed (0 from FrameTime, 28 from 1000/FPS)" \
    "not in record  not in record 1000/FPS" \
    "FrameTime, the gl / swap / show / frame means and the GL error lines are not in record"
case "$pgtab" in
    *"[terrain] <default>"*" 6 "*"166.67 not in record"*) ok "pages table: terrain 6 FPS, 166.67 ms/frame" ;;
    *) bad "pages table: terrain row not 6 FPS, 166.67 ms/frame" ;;
esac
pgdiff=$(python3 "$HERE/common-tally.py" --gm-diff "$pg/glmark2-pages.txt" "$pg/glmark2-pages.txt" 2>&1)
pg_expect diff "$pgdiff" \
    "scenes moved by more than 5%: 0 of 30" \
    "ms/frame: A 0 from FrameTime, 28 from 1000/FPS; B 0 from FrameTime, 28 from 1000/FPS" \
    "score A not in record, B not in record"
pgpic=$(python3 "$HERE/common-tally.py" --gm-pictures "$pg/glmark2-pages.txt" imx8mp 2>&1)
pg_expect pictures "$pgpic" \
    "glmark2 pictures against column imx8mp: 4 scenes, match 0, mismatch 2, absent 1, not-in-record 1"
# the same file in a run directory is found there; a console beats it (no console in the fixture)
pgrun=$(mktemp -d)
mkdir "$pgrun/GM-run"
cp "$pg"/20261018-0000-GM-aaaaaaaa/*.txt "$pgrun/GM-run/"
cp "$pg/glmark2-pages.txt" "$pgrun/GM-run/"
pgrow=$(python3 "$HERE/common-tally.py" imx8mp --row "GM=$pgrun/GM-run" 2>&1)
pg_expect run-dir "$pgrow" "glmark2 cell amber; scenes in glmark2-pages.txt 30"
rm "$pgrun/GM-run/glmark2-pages.txt"
pgnone=$(python3 "$HERE/common-tally.py" imx8mp --row "GM=$pgrun/GM-run" 2>&1)
pg_expect without "$pgnone" "glmark2 cell green (record only); per-scene lines absent (no console)"
rm -rf "$pgrun"

echo
# ---- 23: tree-diff-selftest.sh ---------------------------------------------
echo
echo "== 23. tree-diff-selftest.sh: tree-diff.py on its fixtures (testdata/tree-diff)"
tdout=$(bash "$HERE/tree-diff-selftest.sh" 2>&1)
tdrc=$?
tdpass=$(printf '%s\n' "$tdout" | grep -c '^  ok ')
if [ "$tdrc" -eq 0 ] && [ "$tdpass" -gt 0 ]; then
    ok "tree-diff-selftest.sh: $tdpass check(s) passed"
else
    bad "tree-diff-selftest.sh: exit $tdrc, $tdpass ok line(s)"
    printf '%s\n' "$tdout" | grep -v '^  ok ' | sed 's/^/        | /'
fi

echo
# ---- 24: licence audit self-test -------------------------------------------
echo
echo "== 24. license_audit.py --self-test (tools/testdata/license_audit)"
LA=$HERE/../license_audit.py
laout=$(python3 -I "$LA" --self-test 2>&1)
larc=$?
lapass=$(printf '%s\n' "$laout" | grep -c '^ok ')
if [ "$larc" -eq 0 ] && [ "$lapass" -gt 0 ] &&
   printf '%s\n' "$laout" | grep -q '^self-test: passed'; then
    ok "license_audit.py --self-test: $lapass fixture check(s) passed"
else
    bad "license_audit.py --self-test: exit $larc, $lapass ok line(s)"
    printf '%s\n' "$laout" | sed 's/^/        | /'
fi

echo
# ---- 25: licence audit, strict on every --fail-on class ---------------------
# Every class must be 0, including undecided (open provenance, see docs/release/license-audit.md):
# a new source file gets the two SPDX lines, a new data file a row in tools/license_audit.allow.
echo "== 25. license_audit.py --fail-on missing-spdx,... over the repository"
larep=$(python3 -I "$LA" --fail-on missing-spdx,unknown-id,third-party-mismatch,generated-mismatch,unused-license,undecided 2>&1)
larc=$?
launk=$(printf '%s\n' "$larep" | sed -n 's/^unknown-id: \([0-9][0-9]*\)$/\1/p')
lamiss=$(printf '%s\n' "$larep" | sed -n 's/^missing-spdx: \([0-9][0-9]*\)$/\1/p')
laund=$(printf '%s\n' "$larep" | sed -n 's/^undecided: \([0-9][0-9]*\)$/\1/p')
laund=${laund:-0}
lamsg="missing-spdx $lamiss, unknown-id $launk, undecided $laund"
if [ -z "$launk" ] || [ -z "$lamiss" ]; then
    bad "license audit: no unknown-id / missing-spdx line in the report (exit $larc)"
    printf '%s\n' "$larep" | tail -5 | sed 's/^/        | /'
elif [ "$larc" -ne 0 ]; then
    bad "license audit: $lamsg, or another --fail-on class (python3 -I tools/license_audit.py)"
else
    ok "license audit: missing-spdx 0, unknown-id 0, undecided 0"
fi

# ---- 26: glmark2-fb.py decodes a synthetic frame dump ----------------------
#
# The frame dump (CONFIG_GLMARK2_FRAME_DUMP) is read on the host: a clean
# log gives a PNG that agrees with the picture value, a lost and a garbled
# row are named, a wrong picture line is refused.
echo
echo "== 26. glmark2-fb.py --self-test"
if fbout=$(python3 -I "$HERE/glmark2-fb.py" --self-test 2>&1); then
    ok "glmark2-fb.py: clean, damaged and disagreeing dumps judged"
else
    bad "glmark2-fb.py --self-test failed"
    printf '%s\n' "$fbout" | tail -8 | sed 's/^/        | /'
fi

# ---- 27: readme-glmark2-check.py on its fixtures ---------------------------
#
# The live README fails this check by design until its boards are measured at
# one commit, so only fixtures (testdata/readme-glmark2/) are gated here.
# Each case: README fixture, RESULTS fixture, ref, expected exit status and a
# word the output must contain.
echo
echo "== 27. readme-glmark2-check.py (testdata/readme-glmark2)"
RG=$HERE/readme-glmark2-check.py
RGD=$HERE/testdata/readme-glmark2
RG_EXTRA=
rgcase() {
    local name=$1 readme=$2 results=$3 ref=$4 want=$5 word=$6 out rc
    out=$(python3 -I "$RG" --readme "$RGD/$readme" --results "$RGD/$results" --ref "$ref" ${RG_EXTRA:-} 2>&1)
    rc=$?
    if [ "$rc" -eq "$want" ] && printf '%s\n' "$out" | grep -q -- "$word"; then
        ok "$name: exit $rc, output has '$word'"
    else
        bad "$name: exit $rc (want $want), output lacks '$word'"
        printf '%s\n' "$out" | sed 's/^/        | /'
    fi
}
rgcase "one commit, a row per board (short and long hash)" \
    pass-README.md pass-RESULTS.md none 0 '^ok:'
rgcase "unknown ref skips the ancestor check with a warning" \
    pass-README.md pass-RESULTS.md no-such-ref-27 0 'warning: ancestor check skipped'
rgcase "boards name different commits" \
    differ-README.md pass-RESULTS.md none 1 'name 2 commits'
rgcase "a board is missing from the README" \
    missing-board-README.md pass-RESULTS.md none 1 'no glmark2 row for Raspberry Pi 4'
rgcase "RESULTS has no row citing the commit" \
    pass-README.md results-missing-RESULTS.md none 1 'Raspberry Pi 4 glmark2 row does not cite'
rgcase "README without the table is a parse error" \
    noparse-README.md pass-RESULTS.md none 2 '^error:'
# --scenes terrain,shadow,refract: figures and a record directory per board
RG_EXTRA="--scenes terrain,shadow,refract"
rgcase "--scenes: figures and a record dir for each board" \
    pass-README.md scenes-pass-RESULTS.md none 0 '^ok:'
rgcase "--scenes: a row without the three figures or a record dir fails" \
    pass-README.md pass-RESULTS.md none 1 'i.MX8MP glmark2 row has no .terrain <n> ms. figure'
rgcase "--scenes: a scene figure is missing" \
    pass-README.md scenes-missing-RESULTS.md none 1 'Raspberry Pi 4 glmark2 row has no .shadow <n> ms'
rgcase "--scenes: a non-numeric figure" \
    pass-README.md scenes-nonnumeric-RESULTS.md none 1 'i.MX8MP glmark2 row has a non-numeric shadow figure .n/a.'
rgcase "--scenes: a record directory is missing" \
    pass-README.md scenes-norecord-RESULTS.md none 1 'i.MX8MP glmark2 row cites no record directory'
rgcase "--scenes: the i.MX8MP row measured on the Armadillo-X2 cites records/x2" \
    pass-README.md scenes-x2-pass-RESULTS.md none 0 '^ok:'
rgcase "--scenes: records/x2 without the X2 note fails" \
    pass-README.md scenes-x2-nonote-RESULTS.md none 1 'i.MX8MP glmark2 row cites no record directory'
RG_EXTRA=

echo "== 28. glmark2-ms.py (testdata/glmark2-ms)"
GMS=$HERE/glmark2-ms.py
GMD=$HERE/testdata/glmark2-ms
for b in pi4 imx8mp am62p split; do
    out=$(python3 -I "$GMS" "$GMD/pass-$b.txt" 2>&1)
    rc=$?
    if [ "$rc" -eq 0 ] && [ "$out" = "$(cat "$GMD/pass-$b.expected")" ]; then
        ok "$b: table as expected, exit 0"
    else
        bad "$b: exit $rc (want 0) or the table differs from pass-$b.expected"
        printf '%s\n' "$out" | sed 's/^/        | /'
    fi
    out=$(python3 -I "$GMS" --cells "$GMD/pass-$b.txt" 2>&1)
    rc=$?
    if [ "$rc" -eq 0 ] && [ "$out" = "$(cat "$GMD/pass-$b.cells")" ]; then
        ok "$b: --cells as expected, exit 0"
    else
        bad "$b: --cells exit $rc (want 0) or differs from pass-$b.cells"
        printf '%s\n' "$out" | sed 's/^/        | /'
    fi
done
gmscase() {
    local name=$1 file=$2 want=$3 word=$4 out rc
    out=$(python3 -I "$GMS" "$GMD/$file" 2>&1)
    rc=$?
    if [ "$rc" -eq "$want" ] && printf '%s\n' "$out" | grep -q -- "$word"; then
        ok "$name: exit $rc, output has '$word'"
    else
        bad "$name: exit $rc (want $want), output lacks '$word'"
        printf '%s\n' "$out" | sed 's/^/        | /'
    fi
}
gmscase "a cut-off FrameTime" fail-damaged.txt 1 'FAIL: damaged scene line'
gmscase "a started scene with no result" fail-missing.txt 1 'FAIL: scene started, no result line'
gmscase "no glmark2 output" fail-nooutput.txt 2 '^error: no glmark2 output'

# ---- 29: pr-verdict.py --selftest -------------------------------------------
#
# The partial-render verdict lines of an AM62P serial log: a pass log, the
# knob-off stop, HWR > 0, a missing case, synthetic logs in the formats the
# driver prints (each pattern cites its source file).
echo
echo "== 29. pr-verdict.py --selftest"
if prout=$(python3 -I "$HERE/pr-verdict.py" --selftest 2>&1); then
    ok "pr-verdict.py: pass, knob-off stop and HWR > 0 logs judged"
else
    bad "pr-verdict.py --selftest failed"
    printf '%s\n' "$prout" | tail -8 | sed 's/^/        | /'
fi

echo
echo "== 30. imx8mp-console-scan-selftest.sh: the console scanner on a synthetic log"
IMX8MP_SCAN_SELFTEST_CHECKS=30
csout=$(bash "$HERE/imx8mp-console-scan-selftest.sh" 2>&1)
csrc=$?
csok=$(printf '%s\n' "$csout" | grep -c '^  ok ')
if [ "$csrc" -eq 0 ] && [ "${csok:-0}" -ge "$IMX8MP_SCAN_SELFTEST_CHECKS" ]; then
    ok "imx8mp-console-scan-selftest.sh: $csok checks passed"
else
    bad "imx8mp-console-scan-selftest.sh: rc $csrc, $csok ok, at least $IMX8MP_SCAN_SELFTEST_CHECKS wanted; $(printf '%s\n' "$csout" | grep 'FAIL' | head -3 | paste -sd';' -)"
fi

# ---- 31: gles3-notpass.py --self-test ----------------------------------------
#
# The not-pass TSV writer (docs/es3/am62p-gles3-notpass.tsv): qpa logs, a
# merged status table and a tree slice directory over a small mustpass list,
# compared byte for byte with testdata/gles3-notpass/expected.tsv (Pass
# dropped, cut-off and unreported cases NoResult, #terminateTestCaseResult
# honoured, the statuses normalised with am62p-gles3-merge.py's norm():
# CompatibilityWarning as QualityWarning, other non-Pass as Fail). It also
# refuses conflicting statuses, a slice naming another commit and sources
# from which nothing at all was read, so an empty input cannot silently
# write a TSV of only NoResult.
echo
echo "== 31. gles3-notpass.py --self-test"
if npout=$(python3 -I "$HERE/gles3-notpass.py" --self-test 2>&1); then
    ok "gles3-notpass.py: the not-pass TSV reproduced from fixtures"
else
    bad "gles3-notpass.py --self-test failed"
    printf '%s\n' "$npout" | tail -8 | sed 's/^/        | /'
fi

# ---- 32-39: the i.MX8MP GLES3 tree tools' own selftests ----------------------
#
# Each runs with bash and is judged by its exit status only (their ok counts
# move as the tools grow). They write synthetic records, so they get a scratch
# directory of their own as TMPDIR and as cwd: under $TMPDIR, or under the
# gitignored target/ when TMPDIR is unset or under /tmp (the merge and
# pipeline selftests refuse /tmp). The scratch directory is removed at the
# end, so the working tree is left as it was.
ROOT=$(cd "$HERE/../.." && pwd)
gl3base=${TMPDIR:-}
case $( [ -n "$gl3base" ] && [ -d "$gl3base" ] && cd "$gl3base" && pwd -P) in
    ''|/tmp|/tmp/*|/var/tmp|/var/tmp/*) gl3base=$ROOT/target; mkdir -p "$gl3base" ;;
esac
gl3tmp=$(mktemp -d "$gl3base/cts-selftest-gles3.XXXXXX")
trap 'rm -rf "$gl3tmp"' EXIT
gl3check() { # number, selftest, ok text
    local out
    echo
    echo "== $1. $2"
    if out=$(cd "$gl3tmp" && TMPDIR="$gl3tmp" bash "$ROOT/tools/cts/$2" 2>&1); then
        ok "$2: $3"
    else
        bad "$2 failed"
        printf '%s\n' "$out" | tail -8 | sed 's/^/        | /'
    fi
}

# 32: imx8mp-gles3-merge.py --selftest on synthetic slices: disjoint slices,
# board-form slices with '-' rows, missing entries refused unless --partial,
# reset verdicts refused, clean and non-clean README verdict lines.
gl3check 32 imx8mp-gles3-merge-selftest.sh "synthetic slices merged, missing entries and resets refused"

# 33: synthetic slice records in the layout the board scripts write
# (imx8mp-gles3-board.sh, log/README.md naming) into imx8mp-gles3-merge.py
# --check (the full 133-entry set, --partial), --notpass and --totals. Its
# documented mismatches print as EXPECTED-MISMATCH and still exit 0.
gl3check 33 imx8mp-gles3-pipeline-selftest.sh "slice records through the record layout into --check, --notpass and --totals"

# 34: imx8mp-gles3-gen.py's default output is the committed
# imx8mp-gles3-tree.txt byte for byte; a trial --split of one large entry
# gives more entries and check-imx8mp-gles3-tree.py still passes on it.
gl3check 34 imx8mp-gles3-gen-selftest.sh "the table regenerated unchanged, a trial --split still checks"

# 35: imx8mp-gles3-board.sh (usage errors, image choice, the hand-off to a stub
# tools/board.sh under a temporary ROOT, never the real one) and
# check-imx8mp-gles3-tree.py (passes on the committed table, fails on broken
# copies of it).
gl3check 35 imx8mp-gles3-wrap-selftest.sh "the board wrapper on a stub board.sh, the tree check on broken copies"

# 36: gles3-triage.py on the real docs/es3/am62p-gles3-notpass.tsv (group
# counts sum to its rows at several depths, host and table columns present)
# and on a synthetic list with a synthetic host file and table.
gl3check 36 gles3-triage-selftest.sh "real and synthetic not-pass lists grouped into issue drafts"

# 37: imx8mp-gles3-preflight.sh on a fake layout of empty stub files (a stage 1
# build tree, an out dir named after a fixed fake commit, ws/hal dirs): all ok,
# a missing stage 1 package, a missing table image, an image named after
# another commit, BOARD_UART unset, a missing table file. The preflight runs
# under env -i with stub env values and a dummy BOARD_UART, so the host's real
# board env never reaches it and its value (never a real address here) must not
# appear in its output; the layout must stay as it was found.
gl3check 37 imx8mp-gles3-preflight-selftest.sh "the session preflight on a fake layout, refusals named, read-only"

# 38: imx8mp-gles3-report.py on synthetic slice records in the pipeline
# selftest's layout: a complete 133-entry run drafts the RESULTS.md, STATUS.md
# (Japanese), ROADMAP.md and issue comment blocks, with the totals row equal to
# merge --totals; an incomplete run exits 1, prints PARTIAL and names the
# missing entries while still drafting; a reset verdict reads as incomplete.
gl3check 38 imx8mp-gles3-report-selftest.sh "slice records drafted into the RESULTS, STATUS and ROADMAP lines"

# 39: imx8mp-gles3-sessions.py on a synthetic 5-row table, a 15-case mustpass
# list and a synthetic Pi 4 record: the per-row case counts, the board-second
# estimates (the Pi 4 lifetime row's measured per-case seconds, the assumed
# defaults for the other groups) and their source column, the watchdog risk
# flag (raised for an at-risk row only with --window and --margin), and the
# --sessions / --session-budget row ranges: contiguous, overlap-free, covering
# the table once, one range for a huge budget.
gl3check 39 imx8mp-gles3-sessions-selftest.sh "case counts, board-second estimates, the risk flag and contiguous session ranges"

# 40: mali-deqp-tally.py --self-test on the synthetic NanoPC-T6 dEQP-GLES2
# slices of testdata/mali-deqp/ (good slices cover, tally and match the pinned
# markdown; each bad fixture fails naming its rule). The selftest pins its own
# count of passed checks, so a check that stops running is a failure here too.
gl3check 40 mali-deqp-tally-selftest.sh "NanoPC-T6 slices covered, tallied and the doc block matched"

# 41: check-pi4-gles3-log.py --self-test (Pi 4 GLES3 record checker on
# synthetic records). Python runs isolated; ok carries its count of cases.
echo
echo "== 41. check-pi4-gles3-log.py --self-test"
pl_out=$(python3 -I "$HERE/check-pi4-gles3-log.py" --self-test 2>&1)
pl_rc=$?
if [ "$pl_rc" -eq 0 ]; then
    ok "check-pi4-gles3-log.py --self-test: $(printf '%s\n' "$pl_out" | grep -Eo '[0-9]+ of [0-9]+ cases ok' | tail -1)"
else
    bad "check-pi4-gles3-log.py --self-test failed: $(printf '%s\n' "$pl_out" | grep FAIL | head -3 | paste -sd';' -)"
fi

# 42: pi4-gles3-acceptance-selftest.sh, run like the gl3check rows; ok carries
# the count of its ok lines.
echo
echo "== 42. pi4-gles3-acceptance-selftest.sh"
if pa_out=$(cd "$gl3tmp" && TMPDIR="$gl3tmp" bash "$ROOT/tools/cts/pi4-gles3-acceptance-selftest.sh" 2>&1); then
    ok "pi4-gles3-acceptance-selftest.sh: $(printf '%s\n' "$pa_out" | grep -c '^ *ok') checks passed"
else
    bad "pi4-gles3-acceptance-selftest.sh failed: $(printf '%s\n' "$pa_out" | grep FAIL | head -3 | paste -sd';' -)"
fi

# 43: mali-deqp-e2e-selftest.sh, the Mali runner's fake-board slices through
# the tally tool (check 40 runs the tally self-test itself). The count of its
# passed checks has a floor, and any FAIL or XFAIL line is a failure, so a
# self-test that silently stops checking turns red here.
MALI_E2E_SELFTEST_CHECKS=27
echo
echo "== 43. mali-deqp-e2e-selftest.sh"
if me_out=$(cd "$gl3tmp" && TMPDIR="$gl3tmp" bash "$ROOT/tools/cts/mali-deqp-e2e-selftest.sh" 2>&1) \
   && ! printf '%s\n' "$me_out" | grep -Eq '^ *(FAIL|XFAIL)' \
   && me_ok=$(printf '%s\n' "$me_out" | sed -n 's/^mali-deqp-e2e-selftest: \([0-9][0-9]*\) checks passed$/\1/p' | tail -n 1) \
   && [ "${me_ok:-0}" -ge "$MALI_E2E_SELFTEST_CHECKS" ]; then
    ok "mali-deqp-e2e-selftest.sh: $me_ok checks passed, no FAIL or XFAIL"
else
    bad "mali-deqp-e2e-selftest.sh failed or did not report at least $MALI_E2E_SELFTEST_CHECKS checks: $(printf '%s\n' "$me_out" | grep -E 'FAIL|checks passed' | head -3 | paste -sd';' -)"
fi

# 44: tools/cts/mali-gles2-tree.txt covers the whole GLES2 mustpass list: every
# one of its 17165 cases matched by exactly one row (check-gles3-tree.py exits
# 0 only then), --max 400 bounding the cases per image.
echo
echo "== 44. mali-gles2-tree.txt covers gles2-mustpass.txt once"
if mt_out=$(python3 -I "$HERE/check-gles3-tree.py" --mustpass "$HERE/gles2-mustpass.txt" --max 400 "$HERE/mali-gles2-tree.txt" 2>&1) \
   && printf '%s\n' "$mt_out" | grep -q '17165 matched once, 0 not matched, 0 matched more than once'; then
    ok "mali-gles2-tree.txt: 17165 cases matched once"
else
    bad "mali-gles2-tree.txt coverage failed: $(printf '%s\n' "$mt_out" | tail -2 | paste -sd';' -)"
fi

# 45: glmark2-picdiff.py judges synthetic picture pairs (the side-by-side, the
# difference image and the numbers a by-eye check of a dumped picture reads).
echo
echo "== 45. glmark2-picdiff.py --self-test"
if pdout=$(python3 -I "$HERE/glmark2-picdiff.py" --self-test 2>&1) \
   && printf '%s\n' "$pdout" | grep -q '^self-test: ok$'; then
    ok "glmark2-picdiff.py: synthetic pairs compared"
else
    bad "glmark2-picdiff.py --self-test failed"
    printf '%s\n' "$pdout" | tail -8 | sed 's/^/        | /'
fi

# 46-51: the NanoPC-T6 slice, rerun, triage and build self-tests, run like
# check 43: TMPDIR in the scratch dir, any FAIL or XFAIL line is a failure, and
# the count of their ok lines has a floor (the third argument; a new check in
# the script needs no edit here). A script that prints its own count
# ("<name>: N checks passed") must print the count of its ok lines; the others
# must end on "<name>: ok". All six run on the host alone (mali-deqp-build-selftest.sh on
# fake cargo, cmake, curl and cross tools, never the real ones).
malicheck() {
    local out name n said
    name=${2%.sh}
    echo
    echo "== $1. $2"
    if out=$(cd "$gl3tmp" && TMPDIR="$gl3tmp" bash "$ROOT/tools/cts/$2" 2>&1) \
       && ! printf '%s\n' "$out" | grep -Eq '^ *(FAIL|XFAIL)' \
       && n=$(printf '%s\n' "$out" | grep -c '^ *ok ') && [ "$n" -ge "$3" ]; then
        said=$(printf '%s\n' "$out" | sed -n "s/^$name: \([0-9]*\) checks passed\$/\1/p")
        if [ -n "$said" ] && [ "$said" != "$n" ]; then
            bad "$2 reported $said checks passed, its ok lines are $n"
        elif [ -z "$said" ] && [ "$(printf '%s\n' "$out" | tail -1)" != "$name: ok" ]; then
            bad "$2 did not end on '$name: ok'"
        else
            ok "$2: $n checks passed, no FAIL or XFAIL"
        fi
    else
        bad "$2 failed or did not pass at least $3 checks (ok lines: $(printf '%s\n' "$out" | grep -c '^ *ok '))"
        printf '%s\n' "$out" | grep -E 'FAIL' | head -3 | sed 's/^/        | /'
        printf '%s\n' "$out" | tail -3 | sed 's/^/        | /'
    fi
}

# 46: mali-slice-redact.py on synthetic slices (addresses, host names,
# serials, home paths and the login user found; clean slices pass; usage and
# unreadable files exit 2).
malicheck 46 mali-slice-redact-selftest.sh 32
# 47: mali-slice-readme.py writes and checks a slice's README.md.
malicheck 47 mali-slice-readme-selftest.sh 34
# 48: mali-rerun-tree.py builds the tree table of the Lost cases of slices.
malicheck 48 mali-rerun-tree-selftest.sh 32
# 49: mali-rerun-tree.py output through mali-deqp-run.sh on the fake board.
malicheck 49 mali-rerun-e2e-selftest.sh 16
# 50: mali-fail-triage.py drafts the cause table and issue list from slices.
malicheck 50 mali-fail-triage-selftest.sh 18
# 51: mali-deqp-build.sh's dry run and its symbol-floor checks on fake tools.
malicheck 51 mali-deqp-build-selftest.sh 30
# 52: mali-family-tree.py builds the tree table of the compile-refused cases by family.
malicheck 52 mali-family-tree-selftest.sh 19

# 58: es2-tree-gate.py on synthetic whole-tree records (plan #351): a Pi 4 and
# an i.MX8MP record that pass, and the Fail, crash, no-result, unaccepted
# NotSupported, early-end, disagreeing results.tsv and no-console records and
# a non-record directory that must not. Run isolated like check 41; its
# "ok" lines are counted, so a case dropped from it turns this red.
es2gate() { # number, script, floor of the ok-line count
    local out n
    echo
    echo "== $1. $2"
    if out=$(cd "$gl3tmp" && TMPDIR="$gl3tmp" bash "$ROOT/tools/cts/$2" 2>&1) \
       && ! printf '%s\n' "$out" | grep -Eq '^ *FAIL' \
       && n=$(printf '%s\n' "$out" | grep -c '^ *ok ') && [ "$n" -ge "$3" ]; then
        ok "$2: $n cases passed, no FAIL"
    else
        bad "$2 failed or did not pass at least $3 cases (ok lines: $(printf '%s\n' "$out" | grep -c '^ *ok '))"
        printf '%s\n' "$out" | tail -4 | sed 's/^/        | /'
    fi
}
es2gate 58 es2-tree-gate-selftest.sh 11

# 53-54: the Pi 4 GLES3 session tools' Python self-tests, run isolated like
# check 41 and judged by their exit status: pi4-console-scan.py on the
# consoles of testdata/pi4-console-scan/ (GPU recoveries, hangs, resets and run
# times per image), pi4-session-readme.py on a synthetic session directory
# (the 'commit: <sha>' line, counts and verdicts, check-pi4-gles3-log.py
# accepting what it wrote).
pi4py() { # number, script, ok text
    local out
    echo
    echo "== $1. $2 --self-test"
    if out=$(cd "$gl3tmp" && TMPDIR="$gl3tmp" python3 -I "$ROOT/tools/cts/$2" --self-test 2>&1); then
        ok "$2: $3"
    else
        bad "$2 --self-test failed"
        printf '%s\n' "$out" | tail -8 | sed 's/^/        | /'
    fi
}
pi4py 53 pi4-console-scan.py "recoveries, hangs, resets and run times read from fixture consoles"
pi4py 54 pi4-session-readme.py "a session README with its commit line, counts and verdicts"
# 59: pi4-gles3-report.py on its hermetic fixtures (the RESULTS/STATUS/ROADMAP
# and issue drafts drawn from session directories).
pi4py 59 pi4-gles3-report.py "the report drafts built from synthetic session directories"

# 55: pi4-gles3-preflight.sh on a fake layout (stage 1, images named after a
# fake commit, the table's rows), the board environment replaced by stubs.
gl3check 55 pi4-gles3-preflight-selftest.sh "the Pi 4 session preflight on a fake layout, refusals named, read-only"

# 56: pi4-session-tally.sh on a synthetic session directory: every console
# tallied with relative paths, an aborted image named, an unknown label
# refused before any tally is written.
gl3check 56 pi4-session-tally-selftest.sh "a Pi 4 session directory tallied, aborts named, unknown labels refused"

# 59: gles3-rerun-rows.py on a synthetic AM62P-shaped tree, mustpass list,
# not-pass list and rule file: case globs, families (rules, message regex,
# family column), range merging, the per-row stderr counts, the error cases.
gl3check 59 gles3-rerun-rows-selftest.sh "the TREE_ROWS of globs and families on a synthetic tree, errors named"

# ---- 57: the licence audit's --fail-on list: three copies, one list -----------
#
# The audit's --fail-on classes are written down three times: the `scope
# licence` row of tools/check.sh (the CI gate), check 25 above (the larep=
# line -- the echo line and the bad message say --fail-on too, but they are
# not commands, so they are not read), and the Evidence command of row 7 of
# docs/release/checklist.md. undecided joined the list with c5295c1c; a copy
# left behind says the gate fails on a class it does not pass, and the three
# would then drift silently. This check runs neither the audit nor check.sh:
# it pulls the comma list out of the three lines. Each place must yield
# exactly one list (none or two names the place, so a moved or doubled line
# fails loudly instead of passing as empty), the three lists must be
# byte-equal, and the list must contain undecided. The two paths outside
# this script are overridable so a doctored copy can show a drift failing;
# the gate runs them unset, on the repository's own files.
echo
echo "== 57. licence audit --fail-on list: check.sh, check 25, checklist row 7"
f57_chk=$(sed -n 's/.*license_audit\.py --fail-on \([a-z,-]\{1,\}\).*/\1/p' \
    "${CTS_SELFTEST_CHECK_SH:-$ROOT/tools/check.sh}")
f57_self=$(sed -n '/^larep=/s/.*--fail-on \([a-z,-]\{1,\}\).*/\1/p' "$HERE/cts-selftest.sh")
f57_row7=$(sed -n 's/^| 7 |.*license_audit\.py --fail-on \([a-z,-]\{1,\}\).*/\1/p' \
    "${CTS_SELFTEST_CHECKLIST:-$ROOT/docs/release/checklist.md}")
# the number of lists one extraction yielded (0 for a moved line, 2+ for a
# doubled one; the empty command substitution leaves nothing to count)
f57_n() { printf '%s' "$1" | grep -c .; }
# a list or list(s) as one line for the message, or `none` for no list
f57_flat() { local f; f=$(printf '%s' "$1" | paste -sd';' -); printf '%s' "${f:-none}"; }
f57_nchk=$(f57_n "$f57_chk")
f57_nself=$(f57_n "$f57_self")
f57_nrow7=$(f57_n "$f57_row7")
if [ "$f57_nchk" -ne 1 ] || [ "$f57_nself" -ne 1 ] || [ "$f57_nrow7" -ne 1 ]; then
    bad "licence audit --fail-on: not exactly one list per place (tools/check.sh $f57_nchk, cts-selftest.sh check 25 $f57_nself, docs/release/checklist.md row 7 $f57_nrow7)"
    printf '        | tools/check.sh: %s\n' "$(f57_flat "$f57_chk")"
    printf '        | cts-selftest.sh check 25: %s\n' "$(f57_flat "$f57_self")"
    printf '        | docs/release/checklist.md row 7: %s\n' "$(f57_flat "$f57_row7")"
elif [ "$f57_chk" != "$f57_self" ] || [ "$f57_self" != "$f57_row7" ]; then
    bad "licence audit --fail-on lists differ (tools/check.sh [$(f57_flat "$f57_chk")], cts-selftest.sh check 25 [$(f57_flat "$f57_self")], docs/release/checklist.md row 7 [$(f57_flat "$f57_row7")])"
elif case "$f57_chk" in *undecided*) true ;; *) false ;; esac; then
    ok "licence audit --fail-on: one list per place, equal, with undecided ($f57_chk)"
else
    bad "licence audit --fail-on: the equal lists lack undecided ($f57_chk)"
fi

# 60: glmark2-mipmap-edge.py on synthetic 800x600 PNGs (the cube's edge, d from
# two rows, tl's pixel, the black rim, the verdict line and exit codes).
echo
echo "== 60. glmark2-mipmap-edge-selftest.sh"
if mp_out=$(TMPDIR="${TMPDIR:-/tmp}" bash "$HERE/glmark2-mipmap-edge-selftest.sh" 2>&1); then
    ok "glmark2-mipmap-edge.py: synthetic edges measured"
else
    bad "glmark2-mipmap-edge-selftest.sh failed"
    printf '%s\n' "$mp_out" | tail -8 | sed 's/^/        | /'
fi

# 61: check-pi4-gles3-results.py on synthetic RESULTS/STATUS/ROADMAP entries:
# a consistent set passes; a wrong sum, a wrong row count, a commit that
# differs between documents and a TSV that disagrees each fail, named. The
# live repository is not checked here (its entries change with the Pi 4 rerun).
gl3check 61 check-pi4-gles3-results-selftest.sh "the Pi 4 ES 3.0 entries checked against tree, mustpass and TSV, four wrong sets named"

# 62: glmark2-results-row.py on synthetic glmark2-ms cells and GM verdict lines
# (the RESULTS.md glmark2 cell, its refusals and exit codes). The tool lands in
# its own commit (plan #392's glmark2-row-tool item); a tree without it says
# skip here rather than failing the row on a missing file, as check 23 does for
# a missing VK-GL-CTS log parser.
echo
echo "== 62. glmark2-results-row-selftest.sh"
if [ ! -f "$HERE/glmark2-results-row-selftest.sh" ]; then
    echo "  skip  glmark2-results-row-selftest.sh not in this tree"
elif gr_out=$(TMPDIR="${TMPDIR:-/tmp}" bash "$HERE/glmark2-results-row-selftest.sh" 2>&1); then
    ok "glmark2-results-row.py: synthetic cells printed and refused"
else
    bad "glmark2-results-row-selftest.sh failed"
    printf '%s\n' "$gr_out" | tail -8 | sed 's/^/        | /'
fi

# 63: glmark2-log-check.sh on synthetic glmark2 log directories (c1: the three
# tally/state files; c2: the redaction expression, one hit per class, matched
# text masked in the output; usage errors exit 2). Run like checks 46-52, its
# ok count with a floor and its last line "<name>: N checks passed".
malicheck 63 glmark2-log-check-selftest.sh 25

# 64: readme-glmark2-strict-selftest.sh on the strict-* fixtures of
# testdata/readme-glmark2/: readme-glmark2-check.py's row-own-run reading (a
# row's commit is its own main <sha>, outside parentheses; scene figures outside
# `at <other>` clauses), the strict check docs-one-commit's one-commit rows
# rely on. The selftest lands in its own commit (plan #392's checker-strict
# item), which this hook is built on, so it is in every tree this runs in: a
# missing or failing one fails the row here rather than skipping. Run like check
# 62: the child judges its own cases and ends on "readme-glmark2-strict-selftest:
# all cases passed", this row is its exit status and one ok line.
echo
echo "== 64. readme-glmark2-strict-selftest.sh"
if rgs_out=$(bash "$HERE/readme-glmark2-strict-selftest.sh" 2>&1); then
    ok "readme-glmark2-check.py: scene ms and the commit read from the row's own run"
else
    bad "readme-glmark2-strict-selftest.sh failed"
    printf '%s\n' "$rgs_out" | tail -8 | sed 's/^/        | /'
fi

# 65: readme-glmark2-check-selftest.sh judges its own cases and ends on
# "readme-glmark2-check-selftest: all cases passed"; this row is its exit status.
echo
echo "== 65. readme-glmark2-check-selftest.sh"
if rgc_out=$(bash "$HERE/readme-glmark2-check-selftest.sh" 2>&1); then
    ok "readme-glmark2-check.py: scenes, verdicts, STATUS, checklist and ROADMAP cases"
else
    bad "readme-glmark2-check-selftest.sh failed"
    printf '%s\n' "$rgc_out" | tail -8 | sed 's/^/        | /'
fi

# 66: the glmark2 fixture mode of website-check.sh, one fixture per expected
# exit status (match 0, mismatch 1 with the figure named, absent 0 and skipped).
echo
echo "== 66. website-check.sh glmark2 fixtures (testdata/website-glmark2)"
wg_dir="$HERE/testdata/website-glmark2"
wg_case() {  # name want-status want-text
    local out rc
    out=$(WEBSITE_GLMARK2_DIR="$wg_dir/$1" bash "$HERE/../website-check.sh" 2>&1); rc=$?
    if [ "$rc" -eq "$2" ] && case "$out" in *"$3"*) true ;; *) false ;; esac; then
        ok "website-check glmark2 $1: exit $2, \"$3\""
    else
        bad "website-check glmark2 $1: exit $rc, wanted $2 with \"$3\""
        printf '%s\n' "$out" | tail -8 | sed 's/^/        | /'
    fi
}
wg_case match 0 "glmark2 fixture ok"
wg_case mismatch 1 "glmark2.pi4: value is"
wg_case absent 0 "glmark2 comparison skipped"

# 67: one-commit-rehearsal-selftest.sh rehearses one-commit-docs.py and both
# checkers on synthetic records; this row is its exit status.
echo
echo "== 67. one-commit-rehearsal-selftest.sh"
if ocr_out=$(bash "$HERE/one-commit-rehearsal-selftest.sh" 2>&1); then
    ok "one-commit-docs.py edit passes readme-glmark2-check.py and website-check.sh; a one-point data.js change fails"
else
    bad "one-commit-rehearsal-selftest.sh failed"
    printf '%s\n' "$ocr_out" | tail -8 | sed 's/^/        | /'
fi

# 68: common-row.py --self-test judges its own cases and ends on
# "common-row.py self-test: ok"; this row is its exit status. common-row.py
# prints the RESULTS.md 'Common set' row, the README table cell and the
# website/data.js fields from one board's common record, so a broken verdict
# would move docs the gate otherwise would not notice.
echo
echo "== 68. common-row.py --self-test"
if cr_out=$(python3 "$HERE/common-row.py" --self-test 2>&1); then
    ok "common-row.py --self-test: verdict, row, cell and data.js fields"
else
    bad "common-row.py --self-test failed"
    printf '%s\n' "$cr_out" | tail -8 | sed 's/^/        | /'
fi

# 69-71: the pr-session and mip3 record-reader selftests, each its own exit
# status. 69 pr-session-selftest.sh (pr-session.sh --dry-run output and
# refusals), 70 mip3-ab-verdict-selftest.sh (arm A / arm E confirmation lines),
# 71 mip3-deqp-diff-selftest.sh (per-case dEQP mipmap.2d verdict diff).
echo
echo "== 69. pr-session-selftest.sh"
if prs_out=$(bash "$HERE/pr-session-selftest.sh" 2>&1); then
    ok "pr-session.sh --dry-run output and refusals"
else
    bad "pr-session-selftest.sh failed"
    printf '%s\n' "$prs_out" | tail -8 | sed 's/^/        | /'
fi

echo
echo "== 70. mip3-ab-verdict-selftest.sh"
if m3v_out=$(bash "$HERE/mip3-ab-verdict-selftest.sh" 2>&1); then
    ok "mip3-ab-verdict: arm A / arm E confirmation lines and refusals"
else
    bad "mip3-ab-verdict-selftest.sh failed"
    printf '%s\n' "$m3v_out" | tail -8 | sed 's/^/        | /'
fi

echo
echo "== 71. mip3-deqp-diff-selftest.sh"
if m3d_out=$(bash "$HERE/mip3-deqp-diff-selftest.sh" 2>&1); then
    ok "mip3-deqp-diff: per-case dEQP mipmap.2d verdict diff between two arms"
else
    bad "mip3-deqp-diff-selftest.sh failed"
    printf '%s\n' "$m3d_out" | tail -8 | sed 's/^/        | /'
fi

# 72: common-images-fw-blob-selftest.sh, common-images.sh's AM62P firmware
# header step (driver/src/fw/pvr_fw_blob.h from PVR_FW_BLOB) in scratch
# checkouts; no Zephyr, no real blob. This row is its exit status.
echo
echo "== 72. common-images-fw-blob-selftest.sh"
if cfb_out=$(sh "$HERE/common-images-fw-blob-selftest.sh" 2>&1); then
    ok "common-images.sh: PVR_FW_BLOB copied when the header is missing, never overwritten, one error without it"
else
    bad "common-images-fw-blob-selftest.sh failed"
    printf '%s\n' "$cfb_out" | tail -8 | sed 's/^/        | /'
fi

# 73: glmark2-one-commit-acceptance-selftest.sh runs the six one-commit
# acceptance checks on the fake trees of testdata/glmark2-one-commit-acceptance/
# (the pass tree and one fail-<cN> overlay per check); this row is its exit
# status.
echo
echo "== 73. glmark2-one-commit-acceptance-selftest.sh"
if oca_out=$(bash "$HERE/glmark2-one-commit-acceptance-selftest.sh" 2>&1); then
    ok "glmark2-one-commit-acceptance: the six checks pass on the pass tree and fail alone per check"
else
    bad "glmark2-one-commit-acceptance-selftest.sh failed"
    printf '%s\n' "$oca_out" | tail -8 | sed 's/^/        | /'
fi

# 74: glmark2-one-commit-issues-selftest.sh builds synthetic common records
# and judges the issue comment texts of glmark2-one-commit-issues.py against
# its .expected files, the commit-agreement refusals and the redaction scan.
echo
echo "== 74. glmark2-one-commit-issues-selftest.sh"
if oci_out=$(bash "$HERE/glmark2-one-commit-issues-selftest.sh" 2>&1); then
    ok "glmark2-one-commit-issues: the issue comment texts from synthetic records"
else
    bad "glmark2-one-commit-issues-selftest.sh failed"
    printf '%s\n' "$oci_out" | tail -8 | sed 's/^/        | /'
fi

# 75, 76: glmark2-ms-selftest.sh (glmark2-ms.py on AM62P, Pi 4 and X2 console
# excerpts) and common-tally-selftest.sh (common-tally.py; it builds
# yakogl-tools, so it needs YAKOGL_TOOLS or cargo on the path), by exit status.
echo
echo "== 75. glmark2-ms-selftest.sh"
if gms_out=$(bash "$HERE/glmark2-ms-selftest.sh" 2>&1); then
    ok "glmark2-ms-selftest.sh: glmark2-ms.py on the board console excerpts"
else
    bad "glmark2-ms-selftest.sh failed"
    printf '%s\n' "$gms_out" | tail -8 | sed 's/^/        | /'
fi

echo
echo "== 76. common-tally-selftest.sh"
if ct_out=$(bash "$HERE/common-tally-selftest.sh" 2>&1); then
    ok "common-tally-selftest.sh: common-tally.py on its fixtures"
else
    bad "common-tally-selftest.sh failed"
    printf '%s\n' "$ct_out" | tail -8 | sed 's/^/        | /'
fi

# 77: board-stage-dated-selftest.sh sources board-stage.sh with
# BOARD_STAGE_SOURCE_ONLY=1 and drives its dated_record in a scratch directory
# under $TMPDIR: the twin is named <YYYYMMDD-HHMM>-common-<H8> from the oldest
# GM run directory, is a hard-linked copy, an existing twin is left alone and
# common-<H8>/ is unchanged. No board, no record directories of the checkout.
# This row is its exit status.
echo
echo "== 77. board-stage-dated-selftest.sh"
if bsd_out=$(bash "$HERE/board-stage-dated-selftest.sh" 2>&1); then
    ok "board-stage.sh: dated_record names the twin from the oldest GM run, hard-links it, leaves an existing twin alone"
else
    bad "board-stage-dated-selftest.sh failed"
    printf '%s\n' "$bsd_out" | tail -8 | sed 's/^/        | /'
fi

if [ "$fail" -eq 0 ]; then
    echo "== all checks passed"
else
    echo "== $fail check(s) FAILED" >&2
fi
[ "$fail" -eq 0 ]
