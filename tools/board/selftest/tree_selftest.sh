#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tree_selftest.sh - tools/board.sh without a board: tree, gm and gm-lines
# under --dry-run, and the image builders the trees run (the baseline's and the
# common set's).
# No input key: what it reads is not traced (it runs board.sh), so it runs
# every time.
# gate-row: row: tools   board.sh self-test: tree
# gate-row: run: no_board_env tools/board/selftest/tree_selftest.sh
#
#   tools/board/selftest/tree_selftest.sh
#
# One part of the self-test of tools/board.sh and the files it sources
# (tools/board/selftest/lib.sh: the launcher, under sh and bash, and the rule
# that every check written here runs). Prints "tree_selftest: N checks, F
# failed, M written but not run"; exit 0 only when F and M are 0.
. "$(dirname "${YK_SELFTEST_COPY:-$0}")/lib.sh"

BO=1 # the checks from here load board.sh functions: bash only

# tree: the three table forms
mkdir -p "$S/pi4img/AA/zephyr" "$S/pi4img/BB/zephyr" "$S/amimg/img1-t/zephyr" "$S/amimg/img2-t/zephyr"
cp "$S/img/pi4.bin" "$S/pi4img/AA/zephyr/zephyr.bin"
cp "$S/img/pi4.bin" "$S/pi4img/BB/zephyr/zephyr.bin"
cp "$S/img/am62p.bin" "$S/amimg/img1-t/zephyr/zephyr.bin"
cp "$S/img/am62p.bin" "$S/amimg/img2-t/zephyr/zephyr.bin"
printf '# a table\n# image AA: one\ndEQP-GLES2.functional.a.*\n\n# image BB: two\ndEQP-GLES2.functional.b.*\n' > "$S/pi4.txt"
out=$(TREE_IMAGE_DIR=$S/pi4img dry pi4 tree "$S/pi4.txt" "$S/tree" 2>&1)
rc=$?
check "pi4 tree (# image labels): rc 0, rows AA and BB each booted" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^=== AA " && hs "$out" | grep -q "^=== BB " && [ "$(hs "$out" | grep -c "0 tryboot\"$")" = 2 ]'
out=$(RETERMINAL_UART=rt-bridge.invalid:1 TREE_IMAGE_DIR=$S/pi4img dry cm4 tree "$S/pi4.txt" "$S/tree" 2>&1)
rc=$?
check "reterminal (cm4) tree (# image labels): rc 0, rows AA and BB each booted by tryboot through the bridge, records measured on the reTerminal, the bridge never printed" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^=== AA " && hs "$out" | grep -q "^=== BB " && [ "$(hs "$out" | grep -c "0 tryboot\"$")" = 2 ] &&
          [ "$(hs "$out" | grep -c "board_measured=reTerminal (CM4")" = 2 ] && ! hs "$out" | grep -q "rt-bridge"'
out=$(BOARD_UART=/dev/ttyUSB9 TREE_IMAGE_DIR=$S/pi4img dry pi4 tree "$S/pi4.txt" "$S/tree" 2>&1)
rc=$?
check "pi4 tree, BOARD_UART a device: the /proc scan and the stty reader, no bridge command" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "scan every /proc/<pid>/fd for /dev/ttyUSB9" && hs "$out" | grep -q "stty -F /dev/ttyUSB9" && ! hs "$out" | grep -q "am62p_netboot_uart.py"'
out=$(BOARD_UART=bridge.invalid:1 TREE_IMAGE_DIR=$S/pi4img dry pi4 tree "$S/pi4.txt" "$S/tree" 2>&1)
rc=$?
check "pi4 tree, BOARD_UART host:port: probe and TCP capture commands, no stty, no /proc scan" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "am62p_netboot_uart.py probe bridge.invalid:1" &&
          hs "$out" | grep -q "am62p_netboot_uart.py capture bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts" && ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd"'
out=$(TREE_IMAGE_DIR=$S/amimg TREE_TAG=t dry am62p tree "$S/am.txt" "$S/tree" 2>&1)
rc=$?
check "am62p tree (img<N>-<tag>): rc 0, rows img1-t and img2-t each booted" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^=== img1-t " && hs "$out" | grep -q "^=== img2-t "'
out=$(TREE_IMAGE=$S/img/imx8mp.bin TREE_ROWS=1 dry imx8mp tree "$S/am.txt" "$S/tree" 2>&1)
rc=$?
check "imx8mp tree (one image, selector): rc 0, TREE_ROWS=1 runs only e01, with selector 1" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^=== e01 .*selector 1" && ! hs "$out" | grep -q "^=== e00" && hs "$out" | grep -q "53450001"'
out=$(TREE_IMAGE=$S/img/x2.bin dry x2 tree "$S/am.txt" "$S/tree" 2>&1)
rc=$?
check "x2 tree (one image, selector): rc 0, both rows booted, the final line names tally" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^=== e00 .*selector 0" && hs "$out" | grep -q "^=== e01 .*selector 1" && hs "$out" | grep -q "^DRY.*tally"'
check "x2 tree: row n writes w1 = 0x5345 | n into LPGPR2, LPGPR0 kept" \
    eval 'hs "$out" | grep -qF "write <LPGPR0 as read> 0x00000000 0x53450000 0x00000000" && hs "$out" | grep -qF "write <LPGPR0 as read> 0x00000000 0x53450001 0x00000000"'
check "x2 tree: no sudo" eval '! hs "$out" | grep -q "sudo"'
check "x2 tree wrote nothing on the host, no stub ran" eval '[ ! -e "$S/tree" ] && untouched'
check "tree wrote nothing on the host" [ ! -e "$S/tree" ]
out=$(BOARD_UART=bridge.invalid:1 TREE_IMAGE=$S/img/imx8mp.bin TREE_ROWS=1 dry imx8mp tree "$S/am.txt" "$S/tree" 2>&1)
rc=$?
check "imx8mp tree, BOARD_UART host:port: probe and TCP capture commands, no stty, no fd scan" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "am62p_netboot_uart.py probe bridge.invalid:1" &&
          hs "$out" | grep -q "am62p_netboot_uart.py capture bridge.invalid:1 <rundir>/console.raw <rundir>/console.ts" && ! hs "$out" | grep -q "stty" && ! hs "$out" | grep -q "/proc/<pid>/fd"'
out=$(TREE_IMAGE=$S/img/imx8mp.bin TREE_ROWS=1 dry imx8mp tree "$S/am.txt" "$S/tree" 2>&1)
check "imx8mp tree, no BOARD_UART: no probe or capture line" eval '! hs "$out" | grep -q "am62p_netboot_uart.py" && ! hs "$out" | grep -q "console.raw"'

# gm: the i.MX8MP's glmark2 pages (kind GM_PAGE), and their decode
out=$(dry imx8mp gm "$S/img/imx8mp.bin" "$S/gm" fps 2>&1)
rc=$?
check "imx8mp gm fps: rc 0, 11 boots gm-f00..gm-f10, the last with selector 0x40a, then gm-lines" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -c "^=== gm-f[0-9][0-9] (")" = 11 ] && hs "$out" | grep -q "^=== gm-f10 .*selector 1034" &&
          hs "$out" | grep -q "5345040a" && hs "$out" | grep -q "tools/board.sh imx8mp gm-lines $S/gm"'
out=$(GM_ROWS=22 dry imx8mp gm "$S/img/imx8mp.bin" "$S/gm" pictures 2>&1)
rc=$?
check "imx8mp gm pictures, GM_ROWS=22: rc 0, only gm-p22a (selector 0x456) and gm-p22b (0x496)" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -c "^=== gm-p[0-9][0-9][ab] (")" = 2 ] && hs "$out" | grep -q "^=== gm-p22a .*selector 1110" &&
          hs "$out" | grep -q "^=== gm-p22b .*selector 1174"'
out=$(dry pi4 gm "$S/img/pi4.bin" "$S/gm" fps 2>&1)
check "pi4 gm: refused (rc 2), the console board prints the lines itself" [ $? = 2 ]
check "gm wrote nothing on the host" [ ! -e "$S/gm" ]
# gm-lines on the synthetic page session of driver/rust/tests/gm-record (record.rs's encoders wrote it)
cp -r "$REPO/driver/rust/tests/gm-record/runs" "$S/gmruns"
"$B" imx8mp gm-lines "$S/gmruns" > /dev/null 2>&1
same "imx8mp gm-lines: the fixture's records decode to its glmark2-pages.txt" \
    "$REPO/driver/rust/tests/gm-record/glmark2-pages.txt" "$S/gmruns/glmark2-pages.txt"

# The baseline (tools/cts/cts-baseline.sh, tools/cts/baseline-tree.txt): the
# five labelled rows on every board, through the same tree runner.
# The tables the dry runs read are copies in tools/testdata/board_selftest/ (the live ones grow).
CB="$HERE/cts/cts-baseline.sh"
for lab in BI BP BN BQ BF; do
    # each board's own image (its watchdog marker), in a labelled directory
    # with the builder's verdict, as am62p-deqp-images.sh and
    # pi4-deqp-images.sh leave them
    mkdir -p "$S/amb/$lab/zephyr" "$S/pib/$lab/zephyr"
    cp "$S/img/am62p.bin" "$S/amb/$lab/zephyr/zephyr.bin"
    cp "$S/img/pi4.bin" "$S/pib/$lab/zephyr/zephyr.bin"
    echo "$lab rc=0 sha256=0 build=none" > "$S/amb/$lab.built"
    echo "$lab rc=0 sha256=0 build=none" > "$S/pib/$lab.built"
done
mkdir -p "$S/imb/baseline/zephyr" && cp "$S/img/imx8mp.bin" "$S/imb/baseline/zephyr/zephyr.bin"
out=$("$HERE/cts/am62p-deqp-images.sh" --dry-run "$TD/board_selftest/baseline-tree.txt" "$S/amb" t 2>&1)
check "baseline table: the AM62P builder names the five rows by label (BI BP BN BQ BF)" \
    eval '[ "$(hs "$out" | cut -d" " -f2 | tr "\n" " ")" = "BI BP BN BQ BF " ]'
out=$("$HERE/cts/am62p-deqp-images.sh" --dry-run "$TD/board_selftest/am62p-full-tree.txt" "$S/amb" t 2>&1)
check "an unlabelled table keeps img<N>-<tag> (am62p-full-tree.txt, 17 rows)" \
    eval '[ "$(hs "$out" | wc -l)" = 17 ] && [ "$(hs "$out" | head -1 | cut -d" " -f2)" = img1-t ] && [ "$(hs "$out" | tail -1 | cut -d" " -f2)" = img17-t ]'
out=$("$HERE/cts/am62p-deqp-images.sh" --dry-run "$TD/board_selftest/am62p-ms4-tree.txt" "$S/amb" t 2>&1)
check "the AM62P multisample table: one MS4 image carrying the rgba8888d24s8ms4 render config" \
    eval '[ "$out" = "1 MS4 dEQP-GLES2.functional.multisample.* [DEQP_GL_CONFIG_NAME=rgba8888d24s8ms4]" ]'
check "dEQP image recipes: symbols, conformance options, carve-outs, tables (check-deqp-images.py)" \
    python3 -I "$HERE/cts/check-deqp-images.py"
check "check-deqp-images.py self-test" python3 -I "$HERE/cts/check-deqp-images.py" --self-test
out=$(PATH="$S/stub:$PATH" "$CB" --dry-run am62p run "$S/amb" "$S/tree" 2>&1)
rc=$?
check "baseline am62p run: rc 0, the five labelled rows each booted" \
    eval '[ "$rc" = 0 ] && for l in BI BP BN BQ BF; do hs "$out" | grep -q "^=== $l " || exit 1; done'
out=$(PATH="$S/stub:$PATH" "$CB" --dry-run pi4 run "$S/pib" "$S/tree" 2>&1)
rc=$?
check "baseline pi4 run: rc 0, the five labelled rows each booted by tryboot" \
    eval '[ "$rc" = 0 ] && [ "$(hs "$out" | grep -c "0 tryboot\"$")" = 5 ] && hs "$out" | grep -q "^=== BF "'
out=$(PATH="$S/stub:$PATH" "$CB" --dry-run imx8mp run "$S/imb" "$S/tree" 2>&1)
rc=$?
check "baseline imx8mp run: rc 0, one image, rows e00..e04 by selector, none past e04" \
    eval '[ "$rc" = 0 ] && hs "$out" | grep -q "^=== e00 " && hs "$out" | grep -q "^=== e04 .*selector 4" && ! hs "$out" | grep -q "^=== e05"'
check "the baseline dry runs wrote nothing on the host" [ ! -e "$S/tree" ]
# The common set (tools/cts/cts-common.sh, tools/cts/common-tree.txt): five
# labelled rows, one image each, on every board through the same tree runner.
CC="$HERE/cts/cts-common.sh"
CT="$TD/board_selftest/common-tree.txt"
for b in am62p pi4 imx8mp; do
    for lab in GM GT; do
        mkdir -p "$S/cm-$b/$lab/zephyr"
        # each row its own bytes, so its run directory's sha8 names the image it booted
        { cat "$S/img/$b.bin"; printf '%s' "$lab"; } > "$S/cm-$b/$lab/zephyr/zephyr.bin"
        echo "$lab rc=0 sha256=0 build=none" > "$S/cm-$b/$lab.built"
    done
done
out=$("$HERE/cts/common-images.sh" --dry-run pi4 "$CT" "$S/cmb" 2>&1)
check "common table: the builder names GM GT, GT is gl_test on the Pi 4" \
    eval '[ "$(hs "$out" | cut -d" " -f1 | tr "\n" " ")" = "GM GT " ] && hs "$out" | grep -q "^GT gl_test -b rpi_4b "'
out=$("$HERE/cts/common-images.sh" --dry-run am62p "$CT" "$S/cmb" 2>&1)
check "common builder: every AM62P row self-arms the RTI without the inherited feeder; GT is gl_test" \
    eval '[ "$(hs "$out" | grep -c "RTI_SELF_ARM=y -DCONFIG_SOC_AM62PX_A53_FEED_INHERITED_WDT=n")" = 2 ] && hs "$out" | grep -q "^GT gl_test -b verdin_am62p/am62p54/a53 "'
out=$("$HERE/cts/common-images.sh" --dry-run imx8mp "$CT" "$S/cmb" 2>&1)
check "common builder: every i.MX8MP row self-arms WDOG1; GT is gl_test" \
    eval '[ "$(hs "$out" | grep -c "GC_BOARD_WDOG_SELF_ARM=y")" = 2 ] && hs "$out" | grep -q "^GT gl_test -b verdin_imx8mp/mimx8ml8/a53 "'
out=$("$HERE/cts/common-images.sh" --dry-run --cases 169,162 --pipe am62p "$CT" "$S/cmb" 2>&1)
check "common builder --cases/--pipe: AM62P gets CONFIG_GL_TEST_CASES on GT only, -pipe on both rows" \
    eval '[ "$(hs "$out" | grep -c "EXTRA_CFLAGS=-pipe")" = 2 ] && [ "$(hs "$out" | grep -c "CONFIG_GL_TEST_CASES=\"169,162\"")" = 1 ] && hs "$out" | grep "^GT " | grep -q "GL_TEST_CASES"'
out=$("$HERE/cts/common-images.sh" --dry-run --cases 169,162 pi4 "$CT" "$S/cmb" 2>&1)
out2=$("$HERE/cts/common-images.sh" --dry-run --cases 5 pi4 "$CT" "$S/cmb" 2>&1)
check "common builder --cases: Pi 4 takes a list as V3D_GL_TEST_CASES, one case as V3D_GL_TEST_CASE" \
    eval 'hs "$out" | grep -q "CONFIG_V3D_GL_TEST_CASES=\"169,162\"" && hs "$out2" | grep -q "CONFIG_V3D_GL_TEST_CASE=5" && ! hs "$out" | grep -q "EXTRA_CFLAGS"'
out=$("$HERE/cts/common-images.sh" --dry-run --cases 1 imx8mp "$CT" "$S/cmb" 2>&1); rc=$?
out2=$("$HERE/cts/common-images.sh" --dry-run --cases 1,x pi4 "$CT" "$S/cmb" 2>&1); rc2=$?
check "common builder --cases: refused on the i.MX8MP and for a non-number (rc 2)" \
    eval '[ "$rc" = 2 ] && [ "$rc2" = 2 ] && hs "$out" | grep -q "no case-list" && hs "$out2" | grep -q "comma-separated"'
# a build directory is reused only with the same HEAD and the same cmake arguments
mkdir -p "$S/cmr/GT/zephyr"
printf 'img' > "$S/cmr/GT/zephyr/zephyr.bin"
cm_sha=$(sha256sum "$S/cmr/GT/zephyr/zephyr.bin" | cut -d' ' -f1)
cm_head=$(git -C "$REPO" rev-parse HEAD)
cm_key() { # the args key of the builder for the given options: its own dry run's arguments
    "$HERE/cts/common-images.sh" --dry-run "$@" GT 2>&1 | sed -n '1s/^GT [^ ]* -b [^ ]* //p' | tr ' ' '\n' | sha256sum | cut -d' ' -f1
}
cm_mark() { echo "head=$cm_head args=$1 sha256=$cm_sha build=none" > "$S/cmr/GT/.complete"; }
cm_mark "$(cm_key pi4 "$CT" "$S/cmr")"
out=$("$HERE/cts/common-images.sh" --dry-run pi4 "$CT" "$S/cmr" GT 2>&1)
out2=$("$HERE/cts/common-images.sh" --dry-run --cases 169,162 pi4 "$CT" "$S/cmr" GT 2>&1)
out3=$("$HERE/cts/common-images.sh" --dry-run --pipe pi4 "$CT" "$S/cmr" GT 2>&1)
check "common builder: a complete build directory is reused only with the same arguments (--cases, --pipe change them)" \
    eval 'hs "$out" | grep -q "GT: existing .*: reuse$" && hs "$out2" | grep -q "GT: existing .*: other$" && hs "$out3" | grep -q "GT: existing .*: other$"'
printf '# image XX: x\nfoo\n' > "$S/cm-bad.txt"
printf 'glmark2\n' > "$S/cm-nolabel.txt"
out=$("$HERE/cts/common-images.sh" --dry-run pi4 "$S/cm-bad.txt" "$S/cmb" 2>&1)
out2=$("$HERE/cts/common-images.sh" --dry-run pi4 "$S/cm-nolabel.txt" "$S/cmb" 2>&1)
rc=$?
check "common builder: an unknown row is named, an unlabelled row refused (rc 2)" \
    eval 'hs "$out" | grep -q "^XX: .foo. is not glmark2" && [ "$rc" = 2 ] && hs "$out2" | grep -q "without a label"'
for b in am62p pi4 imx8mp; do
    out=$(PATH="$S/stub:$PATH" "$CC" --dry-run "$b" run "$S/cm-$b" "$S/tree" 2>&1)
    rc=$?
    check "common $b run: rc 0, the two labelled rows each booted from their own directory" \
        eval '[ "$rc" = 0 ] && hs "$out" | [ "$(grep -cE "^=== (GM|GT) \\(zephyr.bin")" = 2 ] &&
              [ "$(for l in GM GT; do hs "$out" | grep -c "^DRY host\$ mkdir -p .*-$l-$(sha256sum "$S/cm-$b/$l/zephyr/zephyr.bin" | cut -c1-8) "; done | tr "\n" " ")" = "1 1 " ]'
done
check "the common dry runs wrote nothing on the host" eval '[ ! -e "$S/tree" ] && [ ! -e "$S/cmb" ]'
BO=0

# am62p: the U-Boot variables the runner writes are put back (arm_undo records,
# arm_restore writes), against a fake board whose environment is a file of
# name=value lines (U-Boot keeps its variables sorted by name: so does the fake)
BO=1
evalb 'eval "$(sed -n "/^bget() {/,/^}/p" "$B")"
eval "$(sed -n "/^arm_undo() {/,/^}/p;/^arm_restore() {/,/^}/p" "$HERE/board/lib/uboot.sh")"'
b() {
    local c=${1% 2>/dev/null}
    eval "set -- $c"
    [ "$1 $2" = "sudo -n" ] || return 9
    case $3 in
    fw_printenv) sed -n "s/^$5=//p" "$S/uenv" ;;
    fw_setenv)
        if [ $# -ge 5 ]; then
            if grep -q "^$4=" "$S/uenv"; then
                awk -v n="$4" -v v="$5" 'index($0, n "=") == 1 { print n "=" v; next } { print }' "$S/uenv" > "$S/uenv.new" && mv "$S/uenv.new" "$S/uenv"
            else printf '%s=%s\n' "$4" "$5" >> "$S/uenv"; fi
        else grep -v "^$4=" "$S/uenv" > "$S/uenv.new"; mv "$S/uenv.new" "$S/uenv"; fi
        sort "$S/uenv" > "$S/uenv.new" && mv "$S/uenv.new" "$S/uenv" ;;
    esac
}
note() { echo "board.sh $BOARD: $*"; }
arm_cycle() {
    arm_undo yako_once yako_src yako_file yako_server > "$S/undo.txt"
    b "sudo -n fw_setenv yako_once tok" && b "sudo -n fw_setenv yako_src net" &&
        b "sudo -n fw_setenv yako_file img-1.bin" && b "sudo -n fw_setenv yako_server server.example"
}
BOARD=am62p DRY=0
printf '%s\n' 'bootcmd=run bootit' 'baudrate=115200' | sort > "$S/uenv"
cp "$S/uenv" "$S/uenv.before"
arm_cycle
b "sudo -n fw_setenv yako_once"
arm_restore > "$S/rest.txt" 2>&1
check "arm_restore, variables unset before the run: the environment is byte-equal to the one before" eval 'cmp -s "$S/uenv" "$S/uenv.before" && grep -q "put back" "$S/rest.txt"'
check "the UNDO line names all four variables" eval 'for v in yako_once yako_src yako_file yako_server; do grep -q "^UNDO: .*fw_setenv $v" "$S/undo.txt" || exit 1; done'
printf '%s\n' 'bootcmd=run bootit' 'yako_src=mmc' 'yako_file=/boot/old dir/my image.bin' 'yako_once=old' 'yako_server=198.51.100.7' | sort > "$S/uenv"
cp "$S/uenv" "$S/uenv.before"
arm_cycle
b "sudo -n fw_setenv yako_once"
arm_restore > "$S/rest.txt" 2>&1
check "arm_restore, variables set before the run (one with spaces): the environment is byte-equal to the one before" eval 'cmp -s "$S/uenv" "$S/uenv.before"'
cp "$S/uenv" "$S/uenv.before"
arm_restore > "$S/rest2.txt" 2>&1
check "a second arm_restore does nothing" eval '[ ! -s "$S/rest2.txt" ] && cmp -s "$S/uenv" "$S/uenv.before"'
arm_cycle
cp "$S/uenv" "$S/uenv.before"
DRY=1 arm_restore > /dev/null 2>&1
check "arm_restore on a dry run writes nothing" eval 'cmp -s "$S/uenv" "$S/uenv.before"'
BOARD=imx8mp arm_restore > /dev/null 2>&1
check "arm_restore on another board writes nothing" eval 'cmp -s "$S/uenv" "$S/uenv.before"'
unset -f b note arm_cycle bget arm_undo arm_restore
check "board.sh calls arm_restore in the arm step's check and in uboot_on_exit" eval '
    [ "$(sed -n "/^uboot_on_exit() {/,/^}/p" "$HERE/board/lib/uboot.sh" | grep -c "arm_restore")" = 1 ] &&
    [ "$(grep -c "^        arm_restore\$" "$HERE/board/lib/uboot.sh")" = 1 ]'
BO=0

check "no stub ran in any dry run (no board, TFTP root or bridge touched)" untouched

part_end
