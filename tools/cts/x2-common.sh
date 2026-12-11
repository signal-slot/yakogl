#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/x2-common.sh --commit <rev> [--rows gm|gt|gm,gt] [--boot kexec-dev|uboot-mmc] [--own] [--dry-run] [--continue]
#   tools/cts/x2-common.sh --self-test
#   tools/cts/x2-common.sh --ssh-guard <dir>
#
# The i.MX8MP common set (GM = glmark2-es2 800x600, 33 scenes; GT = gl_test,
# tools/cts/common-tree.txt) on the Armadillo-X2, in the record format of
# `tools/cts/board-stage.sh imx8mp common`. The Verdin i.MX8MP is off the farm
# (farm rule of 2026-11-27): the X2 has the same SoC and GPU, and every record
# this script writes says it was measured there.
#
# What it does, in order, and stops at the first failure:
#   1. <rev> must be an ancestor of origin/main (X2C_MAIN_REF), else exit 3
#      before anything is built or touched. A short rev is resolved first.
#   2. a git worktree is checked out at the commit (X2C_WORK, default
#      build/x2-common under the checkout); images are built from it only,
#      never from the working tree: one west build for GM (glmark2, the
#      sample's default scenes) and one for GT (gl_test, default case list),
#      for armadillo_x2/mimx8ml8/a53 with CONFIG_GC_BOARD_WDOG_SELF_ARM=y.
#      An image without 'gc_wdog_arm: armed' is refused (exit 3).
#   3. the worktree's own tools/board.sh runs the rows (`board.sh x2 tree
#      common-tree.txt <outdir>`, TREE_IMAGE_DIR). That is the kexec-dev route:
#      board.sh stages the image and the record tools only under /tmp on the
#      board (a tmpfs, gone with the reset that ends the run), reads the record
#      through /dev/mem and the console (UART2). This script itself reaches
#      the board only with X2C_REKEY=1 (below: one ssh read of authorized_keys,
#      and the key put back into the tmpfs through the console); it writes
#      nothing to /boot, U-Boot variables,
#      fsbla/metadata/fip partitions or the eMMC, never repartitions, never
#      loads or unloads a kernel module and never touches Tailscale or sshd.
#      Whatever stops containers (X2_STOP_CONTAINERS=1, with its UNDO line
#      printed first) is board.sh's, and only when the caller sets it.
#   4. the records are redacted (console-redact.py over every file, with the
#      login name of BOARD_HOST as --user), the marker is written, the per-scene
#      ms/frame table is made from the GM console, and common-tally.py's tally
#      is kept beside them.
#
# Records (gitignored, tools/cts/README.md):
#   records/imx8mp/common-<sha8>/                      what common-row.py reads:
#     tree.txt, <YYYYMMDD-HHMM>-GM-<sha8>/, <...>-GT-<sha8>/ (meta.txt,
#     INDEX.txt, console.txt), measured-on, ms-per-scene.tsv, tally.txt,
#     x2-common.log
#   records/imx8mp/<YYYYMMDD-HHMM>-x2-common-<sha8>/   a dated copy of it (the
#                                                      directory a RESULTS row cites)
# measured-on holds the line 'measured-on: armadillo-x2' (then a note that it
# stands in for the Verdin i.MX8MP); it is in both directories. A record dir
# that exists is refused (move it away): a run never overwrites a record.
#
# When ssh does not come back after a row's reset (on a lent farm task machine
# the ssh key installed for the lease does not survive the reset), board.sh
# ends that row not_back after its 1500 s wait, reads no SNVS words and stops
# the tree (rc 5). The console (BOARD_UART) still has the row: a not_back run
# whose console.txt holds its end line ('glmark2: score N: ...' for GM,
# 'gl_test: all: ...' for GT) is marked in its meta.txt
#   snvs=not read, ssh did not return after reset
#   console_only=1 (...)       and console_end=<the end line>
# and tally.txt gains a 'console-only rows' block with the console's figures
# (score, scenes ran/failed/unsupported, GL errors, out-of-memory scenes; the
# gl_test pass/total). common-row.py accepts such runs (its console-only path).
# A not_back run without the end line is marked console_only=incomplete.
#   - GM and GT both have a run, each done or console-only: the record is
#     finished as usual (exit 0, the console-only rows named).
#   - GM console-only and no GT run (the GT row needs ssh before its jump): the
#     record is kept without a dated copy, exit 5. Once ssh answers the board
#     again (connected's lease, or X2C_REKEY=1 below), run again
#     with --continue: the same commit, the same images (not rebuilt, so
#     board.sh's tree skips the finished GM run by its image hash), the GT row
#     into the same record, then the dated copy.
# --continue needs the record and both built images of an earlier run.
#
# A refused ssh (authentication refused, or the host key changed) is not "not
# back yet": board.sh runs with the ssh guard first on PATH (ssh_guard, below;
# --ssh-guard <dir> writes it for imx8mp-glmark2-dumps.sh), which stops
# board.sh at the first refusal. This script then prints the guard's one line
# ("x2: ssh refused after jump (...): lease key lost, needs the farm to
# reinstall keys or a person"), redacts the partial record if there is one and
# exits 6. No later row is run; the key needs the farm or a person.
#
# Environment (nothing defaults to a machine, address or device):
#   ZEPHYR_WS     the west workspace (required)
#   GLMARK2_SRC   the glmark2 checkout of the sample (required when gm is a row)
#   BOARD_HOST    user@host of the X2 (required; read by board.sh)
#   BOARD_UART    the X2's console, as board.sh reads it (required: the record
#                 carries the console log and the per-scene figures from it)
#   X2_TOOLS      the directory of kexec_zephyr and snvs_lpgpr (board.sh's;
#                 default the worktree's driver/tools/kexec-zephyr; set, both are
#                 copied there, for a board.sh that reads only its checkout)
#   WEST_VENV     as the other cts scripts
#   X2C_MAIN_REF  the ref the commit must be on (default origin/main)
#   X2C_REPO      the checkout (default this script's)
#   X2C_WORK      where the worktree and the builds go
#   X2C_RECORDS   where records/ is (default <checkout>/records)
#   X2C_WEST, X2C_MODULES_SH, X2C_BOARD_SH  stubs for the self-test
#                 (X2C_BOARD_SH default: tools/board.sh of the worktree)
#   X2C_REKEY     1: ssh comes back after every reset without a person (below)
#   X2C_CONSOLE_USER  the console login of X2C_REKEY=1 (default root). No
#                 password is ever typed on the console (driver/docs/x2-ssh-key.md):
#                 a login that asks for one stops the run before board.sh
#   X2C_CONSOLE_CMD  a command that relays the console on stdin/stdout
#                 (default: a relay of BOARD_UART, rfc2217://host:port, host:port
#                 or a device); X2C_CONSOLE_WAIT_S (20) bounds each console step,
#                 X2C_REKEY_TRIES (3) the failed dialogs in a row after a reset
#
# X2C_REKEY=1: the lease key across the reset, with nothing persisted. On a lent
# machine the key connected wrote into the board's /root/.ssh/authorized_keys
# lives in the overlay's tmpfs and the reset that ends each row erases it
# (driver/docs/x2-ssh-key.md). Before board.sh, the script saves the live
# authorized_keys (one ssh cat; kept under X2C_WORK, mode 600, removed at the
# end), holds the console itself (board.sh reads it as X2_CONSOLE_LOG, with
# BOARD_UART unset, so there is one client) and logs in on it once to show the
# login and the key command work (else exit 2, nothing run on the board).
# board.sh's return check then pings through a shim that answers as one ssh
# login does; when sshd refuses the key ("Permission denied": Linux is up, the
# key is gone) the shim logs in on the console, appends the saved lines the live
# file lacks (echo off, base64), logs out and asks ssh again, so the row ends
# done and the tree goes on. Every console step has its bound; after
# X2C_REKEY_TRIES failed dialogs the shim gives up, board.sh's next ssh is
# refused, ssh_guard stops the run (exit 6) and the script names the console's
# cause ("the console gave nothing in 20 s", "the console login asks for a
# password", ...). Nothing goes to the eMMC, sshd,
# Tailscale or a kernel module; no service is started anywhere.
#
# --boot FORM   kexec-dev (default: the behaviour above) or uboot-mmc (Atmark's
#               U-Boot loads the image from the eMMC; board.sh's backend of that
#               name). FORM is passed as BOARD_BOOT to the worktree's board.sh,
#               and the verdict line in every GM/GT run's INDEX.txt (console-only
#               rows too: their verdict is not_back, still with boot=FORM) must
#               say boot=FORM. If one does not, the record is redacted, gets no
#               marker and no dated copy, and the script exits 3. Another value,
#               or none, is exit 2.
# --own         the records are the X2's own board, not the Verdin's stand-in:
#               records/x2/common-<sha8>/ and records/x2/<YYYYMMDD-HHMM>-x2-common-<sha8>/,
#               with the marker file board.txt ('board: armadillo-x2' and
#               'boot: <form>') and no measured-on. Needs --boot uboot-mmc:
#               kexec-dev is a development form and makes no own rows (exit 2).
# --continue works in the same directory the first run used (records/x2 with
# --own, else records/imx8mp) and refuses (exit 2) a record made with another
# --boot or another --own setting: its marker file (board.txt / measured-on) and
# the boot= of its INDEX.txt files must agree with the options of the call.
#
# --rows ROWS   gm, gt or gm,gt (the default, everything above). With one row
#               (one board session per row): only that row's image is built
#               (img-<sha8>-<row> under X2C_WORK), board.sh's tree gets a one-row
#               copy of the worktree's tools/cts/common-tree.txt
#               (X2C_WORK/common-tree-<sha8>-<row>.txt) and the records are
#                 records/imx8mp/common-<sha8>-<row>/                (e.g. common-dfabc888-gt)
#                 records/imx8mp/<YYYYMMDD-HHMM>-x2-<row>-<sha8>/    its dated copy
#               (records/x2/... with --own), each with measured-on (or board.txt),
#               tally.txt, x2-common.log and, for gm, ms-per-scene.tsv. The row
#               finishes as above: done, or from the console when ssh does not
#               come back after its reset (exit 0 either way); there is no
#               second row to wait for, so a one-row run never asks for
#               --continue (--continue needs gm,gt; exit 2). The board's
#               result row is then made from the two one-row records:
#                 tools/cts/common-row.py --gm-dir records/imx8mp/<...>-x2-gm-<sha8>/ \
#                                         --gt-dir records/imx8mp/<...>-x2-gt-<sha8>/
#               Two board sessions, one lease each, ssh answering at each start:
#                 session 1: tools/cts/x2-common.sh --commit <rev> --rows gt
#                 session 2: tools/cts/x2-common.sh --commit <rev> --rows gm
#               (either order; each needs ZEPHYR_WS, BOARD_HOST, BOARD_UART,
#               GLMARK2_SRC for gm and, for a board.sh without them, X2_TOOLS).
#
# --dry-run builds nothing and touches no board: it prints the commit, the
# directories and the commands (a missing environment variable is named, not
# fatal). --self-test needs no board and no environment.
set -uo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
REPO=${X2C_REPO:-$(cd "$HERE/../.." && pwd)}
MAIN_REF=${X2C_MAIN_REF:-origin/main}
ZBOARD=armadillo_x2/mimx8ml8/a53
MARKER='gc_wdog_arm: armed'

die() { echo "x2-common: $1" >&2; exit "${2:-2}"; }
usage() { die "usage: tools/cts/x2-common.sh --commit <rev> [--rows gm|gt|gm,gt] [--boot kexec-dev|uboot-mmc] [--own] [--dry-run] [--continue] | --self-test | --ssh-guard <dir>"; }

# ---- the record steps (also what the self-test runs against stubs) -------------
# write_marker DIR
write_marker() {
    if [ "${OWN:-0}" = 1 ]; then
        printf 'board: armadillo-x2\nboot: %s\n' "$BOOT" > "$1/board.txt"
        return
    fi
    printf 'measured-on: armadillo-x2\nnote: i.MX 8M Plus, GC7000UL; stands in for the Verdin i.MX8MP (farm rule of 2026-11-27)\n' > "$1/measured-on"
}
# ms_table GMDIR > table: scene, ms/frame, fps (common-tally.py's glmark2_speed on console.txt)
ms_table() {
    python3 -I - "$HERE/common-tally.py" "$1/console.txt" << 'EOF'
import importlib.util, sys
spec = importlib.util.spec_from_file_location("common_tally", sys.argv[1])
m = importlib.util.module_from_spec(spec); sys.modules["common_tally"] = m; spec.loader.exec_module(m)
text = open(sys.argv[2], encoding="utf-8", errors="replace").read()
sp = m.glmark2_speed(text)
print("scene\tms/frame\tfps")
for s in sp["scenes"]:
    ms = "-" if s["ms"] is None else "%.2f" % s["ms"]
    fps = "-" if s["fps"] is None else str(s["fps"])
    print("%s\t%s\t%s" % (s["name"], ms, fps))
print("# score %s, %d scenes" % (sp["score"], len(sp["scenes"])))
EOF
}
# last_run REC LABEL: the newest run directory of the row LABEL
last_run() { find "$1" -maxdepth 1 -type d -name "*-$2-*" | sort | tail -1; }
# console_only_mark REC: every row's newest run that board.sh ended not_back
# after its jump (ssh did not return after the reset) gets its console marks in
# meta.txt: console_only=1 with its end line, else console_only=incomplete
console_only_mark() {
    local l d end re
    for l in GM GT; do
        d=$(last_run "$1" "$l")
        { [ -n "$d" ] && [ -f "$d/INDEX.txt" ]; } || continue
        grep -q '^verdict: .* verdict=not_back ' "$d/INDEX.txt" || continue
        grep -q '^jump=ok$' "$d/meta.txt" 2> /dev/null || continue
        grep -q '^console_only=' "$d/meta.txt" && continue
        if [ $l = GM ]; then re='glmark2: score [0-9]+: [0-9]+ scenes ran, [0-9]+ failed, [0-9]+ unsupported'
        else re='gl_test: all: [0-9]+ of [0-9]+ cases failed.*'; fi
        end=$(grep -aoE "$re" "$d/console.txt" 2> /dev/null | tail -1)
        {
            echo "snvs=not read, ssh did not return after reset"
            if [ -n "$end" ]; then
                echo "console_only=1 (x2-common.sh: the figures are console.txt's; board.sh's verdict not_back stands)"
                echo "console_end=$end"
            else
                echo "console_only=incomplete (x2-common.sh: console.txt has no end line of the row)"
            fi
        } >> "$d/meta.txt"
        echo "x2-common: $l: ssh did not return after the reset; ${end:+finished from the console: $end}${end:-the console has no end line either}"
    done
}
# row_ok REC LABEL: the row's newest run is done or console-only
row_ok() {
    local d; d=$(last_run "$1" "$2")
    [ -n "$d" ] && [ -f "$d/INDEX.txt" ] || return 1
    grep -q '^verdict: .* verdict=done ' "$d/INDEX.txt" || grep -q '^console_only=1' "$d/meta.txt" 2> /dev/null
}
# console_tally REC: tally.txt's block for the console-only rows (nothing without one)
console_tally() {
    local gm gt
    gm=$(last_run "$1" GM); gt=$(last_run "$1" GT)
    grep -qs '^console_only=' "$gm/meta.txt" "$gt/meta.txt" || return 0
    python3 -I - "$HERE/common-tally.py" "$gm" "$gt" << 'EOF'
import importlib.util, os, re, sys
spec = importlib.util.spec_from_file_location("common_tally", sys.argv[1])
m = importlib.util.module_from_spec(spec); sys.modules["common_tally"] = m; spec.loader.exec_module(m)
def rd(p):
    try:
        return open(p, encoding="utf-8", errors="replace").read()
    except OSError:
        return ""
print("x2-common: console-only rows (ssh did not return after the reset: board.sh's verdict not_back stands)")
for lab, d in (("GM", sys.argv[2]), ("GT", sys.argv[3])):
    mk = re.search(r"^console_only=(\S+)", rd(os.path.join(d, "meta.txt")) if d else "", re.M)
    if not mk:
        continue
    con = rd(os.path.join(d, "console.txt"))
    line = "  %s %s: snvs: not read, ssh did not return after reset; " % (lab, os.path.basename(d))
    if mk.group(1) != "1":
        print(line + "console: incomplete (no end line), not a result")
    elif lab == "GM":
        sp = m.glmark2_speed(con)
        s = re.findall(r"glmark2: score (\d+): (\d+) scenes ran, (\d+) failed, (\d+) unsupported", con)[-1]
        gs = m.glmark2_scenes(con)
        cls = {}
        for c in list(gs["scenes"].values()) + [gs["outside"]]:
            for k, v in c.items():
                cls[k] = cls.get(k, 0) + v
        oom = sorted(n for n, c in gs["scenes"].items() if c.get("out-of-memory") or c.get("tiled-copy"))
        print(line + "console: score %s, %s scenes ran, %s failed, %s unsupported; %d per-scene ms/frame lines; "
              "GL errors %d; out-of-memory scenes %d%s" % (s[0], s[1], s[2], s[3], len(sp["scenes"]),
              cls.get("gl-error", 0), len(oom), " (%s)" % ", ".join(oom) if oom else ""))
    else:
        g = m.gl_test_from_console(con)
        print(line + "console: gl_test %s of %s passed%s" % (g["passed"], g["total"],
              ", failing " + ",".join(map(str, g["failing"])) if g["failing"] else ""))
EOF
}
# redact_rec REC: console-redact.py over every file but the pictures, with the
# login name of BOARD_HOST as --user. Every path that leaves a record runs it.
redact_rec() {
    local user=${BOARD_HOST%%@*}
    [ "$user" = "${BOARD_HOST:-}" ] && user=
    find "$1" -type f ! -name '*.jpg' -print0 | xargs -0 -r python3 -I "$HERE/console-redact.py" ${user:+--user "$user"} > /dev/null ||
        die "redaction failed in $1" 4
}
# check_boot REC FORM: every GM/GT run directory's INDEX.txt has a verdict line
# naming boot=FORM (a not_back console-only row's too); fails on the first that does not
check_boot() {
    local d
    for d in "$1"/*-GM-* "$1"/*-GT-*; do
        [ -d "$d" ] || continue
        grep -qE "^verdict: .* boot=$2( |\$)" "$d/INDEX.txt" 2> /dev/null || return 1
    done
}
# continue_check REC FORM OWN: the record of an earlier run was made with this --boot and --own
continue_check() {
    local rec=$1 form=$2 own=$3 d
    if [ "$own" = 1 ]; then
        [ ! -e "$rec/measured-on" ] || die "--continue --own: $rec was made without --own (it has measured-on)"
        [ ! -f "$rec/board.txt" ] || grep -qx "boot: $form" "$rec/board.txt" ||
            die "--continue: $rec was made with another --boot ($(grep '^boot:' "$rec/board.txt")), not $form"
    else
        [ ! -e "$rec/board.txt" ] || die "--continue: $rec was made with --own (it has board.txt): run it again with --own --boot $(sed -n 's/^boot: //p' "$rec/board.txt")"
    fi
    for d in "$rec"/*-GM-* "$rec"/*-GT-*; do
        [ -d "$d" ] || continue
        grep -qE "^verdict: .* boot=$form( |\$)" "$d/INDEX.txt" 2> /dev/null ||
            die "--continue: ${d##*/} was not run with boot=$form: this record was made with another --boot"
    done
}
# finish_record REC DATED: marker, redaction, ms table, tally, dated copy (none for an empty DATED)
# (the rows of LABELS: a one-row record has no GM run and no ms-per-scene.tsv with --rows gt)
finish_record() {
    local rec=$1 dated=$2 gm=
    if [[ " ${LABELS:-GM GT} " == *" GM "* ]]; then
        gm=$(find "$rec" -maxdepth 1 -type d -name '*-GM-*' | sort | tail -1)
        [ -n "$gm" ] || die "no GM run directory in $rec" 4
        [ -f "$gm/console.txt" ] || die "the GM run has no console.txt (BOARD_UART): the per-scene figures need it" 4
    else
        [ -n "$(last_run "$rec" GT)" ] || die "no GT run directory in $rec" 4
    fi
    redact_rec "$rec"
    write_marker "$rec"
    if [ -n "$gm" ]; then ms_table "$gm" > "$rec/ms-per-scene.tsv" || die "cannot make the per-scene table" 4; fi
    python3 -I "$HERE/common-tally.py" imx8mp "$rec" > "$rec/tally.txt" 2>&1
    echo "x2-common: tally rc=$? (tally.txt)"
    console_tally "$rec" >> "$rec/tally.txt" || die "cannot write the console-only rows into tally.txt" 4
    [ -n "$dated" ] || return 0
    [ ! -e "$dated" ] || die "$dated exists" 4
    mkdir -p "$(dirname "$dated")" && cp -a "$rec" "$dated" || die "cannot write $dated" 4
}
# ping_shim DIR: board.sh's return check after the jump (kexec_wait_back) pings
# the host part of BOARD_HOST. A host that ssh reaches but ping does not (an
# ssh config alias, a forwarded port) never reads as back, so every row ended
# not_back after board.sh's 1500 s and the tree stopped before GT (run-x2-common,
# 2026-11-27). When that host does not answer one ping, DIR/ping goes first on
# PATH: it ignores its arguments and answers as one ssh login to BOARD_HOST does.
ping_shim() {
    local host=${BOARD_HOST#*@}
    ping -c1 -W1 "$host" > /dev/null 2>&1 && return 0
    mkdir -p "$1" || die "cannot create $1"
    printf '#!/bin/bash\n# x2-common ping shim: ssh stands in for ping\nexec timeout 10 ssh -o BatchMode=yes -o ConnectTimeout=5 "$X2C_PING_SSH" true < /dev/null > /dev/null 2>&1\n' > "$1/ping"
    chmod +x "$1/ping"
    export X2C_PING_SSH=$BOARD_HOST PATH=$1:$PATH
    echo "x2-common: the board host answers no ping: the return check asks ssh instead ($1/ping)"
}

# ssh_guard DIR: DIR/ssh, to go first on PATH for one board.sh x2 run (this
# script's tree, imx8mp-glmark2-dumps.sh's run). Why (hang-cause, plan #345,
# 2026-12-10): after a crash-route jump the lease key, kept in the rootfs's
# tmpfs overlay, is gone and the host key may change, so ssh can never return;
# board.sh's kexec_wait_back and lease_take read that refusal as "not back
# yet" and waited out X2_WAIT_BACK_MAX and LOCK_WAIT/the watchdog, scene after
# scene, for days. The guard runs the real ssh (the one on PATH when the guard
# is made) with the same arguments, stdin and stdout, and passes its stderr
# and exit status on, and classifies a failure from ssh's own stderr:
#   - refused: exit 255 with "Permission denied (", "Too many authentication
#     failures", "Host key verification failed" or "REMOTE HOST IDENTIFICATION
#     HAS CHANGED". The key cannot come back without the farm reinstalling it
#     or a person: the first refusal writes one line to DIR/refused and to
#     stderr,
#       x2: ssh refused after jump (<authentication refused|host key changed>): lease key lost, needs the farm to reinstall keys or a person
#     ("before any jump" when DIR/jumped does not exist) and sends TERM to the
#     pid in DIR/pid (the board.sh process; its EXIT trap stops the console
#     capture and gives the lease back). The caller reads DIR/refused and ends
#     with exit 6.
#   - anything else (no route, a timeout, a remote command's own failure):
#     passed on as it is; board.sh waits as before.
# An ssh whose command is the crash-route jump (kexec_zephyr/kexec-zephyr ...
# --crash) creates DIR/jumped first (removed again when that ssh is refused).
# Nothing is written to the board, no key is installed, no retry is added and
# no limit is changed. Status 0: DIR/ssh written (the caller puts DIR first on
# PATH and writes DIR/pid); 1: no ssh on PATH, no guard (board.sh as before).
ssh_guard() {
    local g=$1 real
    real=$(command -v ssh) || real=
    if [ -z "$real" ] || [ "$real" = "$g/ssh" ]; then
        echo "x2-common: no ssh on PATH: board.sh runs without the ssh guard" >&2
        return 1
    fi
    mkdir -p "$g" || die "cannot create $g"
    {
        echo '#!/bin/bash'
        echo '# x2 ssh guard, written by tools/cts/x2-common.sh (ssh_guard; its comment says why)'
        printf 'G=%q REAL=%q\n' "$g" "$real"
        cat << 'GUARD'
# the real ssh runs without this directory on PATH: it may be a wrapper that
# looks `ssh` up on PATH again (a farm task machine's ssh adds the lease's
# configuration and runs the next ssh on PATH), and with the guard still on
# PATH it found the guard, which ran the wrapper, which found the guard: a
# loop that hung board.sh's first ssh (its lease) until the step's limit
p=
IFS=: read -ra ds <<< "$PATH"
for x in "${ds[@]}"; do [ "$x" = "$G" ] || p=$p${p:+:}$x; done
PATH=$p
jump=
case "$*" in *kexec[_-]zephyr*--crash*) jump=1; : > "$G/jumped" ;; esac
e=$(mktemp "$G/err.XXXXXX") || exec "$REAL" "$@"
rc=0
"$REAL" "$@" 2> "$e" || rc=$?
cat "$e" >&2
kind=
if [ "$rc" = 255 ]; then
    if grep -Eq 'Host key verification failed|REMOTE HOST IDENTIFICATION HAS CHANGED' "$e"; then kind="host key changed"
    elif grep -Eq 'Permission denied \(|Too many authentication failures' "$e"; then kind="authentication refused"; fi
fi
rm -f "$e"
[ -n "$kind" ] || exit "$rc"
[ -z "$jump" ] || rm -f "$G/jumped"
if [ -e "$G/jumped" ]; then
    line="x2: ssh refused after jump ($kind): lease key lost, needs the farm to reinstall keys or a person"
else
    line="x2: ssh refused before any jump ($kind): the board takes no lease key of this machine, needs the farm to reinstall keys or a person"
fi
if (set -C; echo "$line" > "$G/refused") 2> /dev/null; then
    echo "$line" >&2
    p=$(cat "$G/pid" 2> /dev/null)
    [ -z "$p" ] || kill -TERM "$p" 2> /dev/null
fi
exit 255
GUARD
    } > "$g/ssh" || die "cannot write $g/ssh"
    chmod +x "$g/ssh"
    rm -f "$g/refused" "$g/jumped" "$g/pid"
}

# ---- X2C_REKEY=1: the lease key put back through the console after each reset ----
# The X2's /root is an overlay over a tmpfs (driver/docs/x2-ssh-key.md): a key
# the lease wrote into /root/.ssh/authorized_keys is gone after the reset that
# ends every row, and board.sh's return check then sees "Permission denied"
# until its 1500 s end (rc 5). Nothing is persisted here. Instead:
#   - before board.sh, the live authorized_keys is read over ssh (one cat) into
#     KD/keys (mode 600, host only, removed at the end), and x2-common holds the
#     console itself (X2C_CONSOLE_CMD, else a relay of BOARD_UART); board.sh
#     gets that capture as X2_CONSOLE_LOG and no BOARD_UART (one client);
#   - one dialog on the console proves the login and the key command work
#     before anything runs (else exit 2, nothing run on the board);
#   - board.sh's return check pings through KD/ping (always, in this mode): it
#     answers as one ssh login does; when sshd answers "Permission denied" the
#     board is up without the key, and the shim logs in on the console
#     (X2C_CONSOLE_USER, default root; a login that asks for a password is not
#     answered: no password is typed on the console), appends the saved lines
#     the live file lacks (typed with echo off, base64 in chunks, into the
#     tmpfs only), logs out and
#     asks ssh again. Every console step waits at most X2C_CONSOLE_WAIT_S (20 s);
#     after X2C_REKEY_TRIES (3) failed dialogs in a row it gives up and says why
#     in KD/rekey.gaveup; board.sh's next ssh is refused and ssh_guard stops
#     the run (exit 6), rekey_report naming the console's cause.
REKEY_W=${X2C_CONSOLE_WAIT_S:-20}
REKEY_TRIES=${X2C_REKEY_TRIES:-3}
REKEY_WHY=
REKEY_FD=
# rk_log KD TEXT: one line of KD/rekey.log (never a key, a password or an address)
rk_log() { echo "$(date -u '+%F %T') $2" >> "$1/rekey.log"; }
con_size() { stat -c %s "$1/console.log" 2> /dev/null || echo 0; }
# con_send TEXT: to the console relay's input (a builtin write: no argv, no
# blocking open; the FIFO is open read-write here)
con_send() { { printf '%s' "$1" >&"$REKEY_FD"; } 2> /dev/null; }
# con_expect KD OFF SECS POKE REGEX...: the index of the first REGEX that a
# console line after byte OFF matches; POKE=1 sends a bare Enter every 4 s.
# Returns 1 after SECS.
con_expect() {
    local d=$1 off=$2 secs=$3 poke=$4 i txt end next
    shift 4
    end=$((SECONDS + secs)); next=$((SECONDS + 4))
    while [ "$SECONDS" -lt "$end" ]; do
        txt=$(tail -c +"$((off + 1))" "$d/console.log" 2> /dev/null | tr -d '\r\000')
        for ((i = 1; i <= $#; i++)); do
            if grep -aqE -- "${!i}" <<< "$txt"; then echo $((i - 1)); return 0; fi
        done
        if [ "$poke" = 1 ] && [ "$SECONDS" -ge "$next" ]; then con_send $'\r'; next=$((SECONDS + 4)); fi
        sleep 0.2
    done
    return 1
}
# con_cmd KD CMD: CMD typed at the shell prompt, then the next prompt
con_cmd() {
    local off; off=$(con_size "$1")
    con_send "$2"$'\r' && con_expect "$1" "$off" "$REKEY_W" 0 '[#$] *$' > /dev/null
}
SH_PROMPT='[#$] *$'
# rekey KD: one console dialog; 0 when the saved key lines are in the live file
# again, else 1 with REKEY_WHY
rekey() {
    local d=$1 off i n b64 k user=${X2C_CONSOLE_USER:-root}
    REKEY_WHY=
    [ -s "$d/keys" ] || { REKEY_WHY="no saved key lines ($d/keys)"; return 1; }
    { [ -f "$d/holder.pid" ] && kill -0 "$(cat "$d/holder.pid")" 2> /dev/null; } ||
        { REKEY_WHY="the console relay is not running (X2C_CONSOLE_CMD or BOARD_UART; its stderr is $d/console.err)"; return 1; }
    exec {REKEY_FD}<> "$d/in" || { REKEY_WHY="cannot open the console relay's input"; return 1; }
    off=$(con_size "$d")
    con_send $'\r'
    if ! i=$(con_expect "$d" "$off" "$REKEY_W" 1 'login: *$' "$SH_PROMPT"); then
        if [ "$(con_size "$d")" -gt "$off" ]; then REKEY_WHY="the console printed no login or shell prompt in ${REKEY_W} s"
        else REKEY_WHY="the console gave nothing in ${REKEY_W} s (X2C_CONSOLE_CMD or BOARD_UART)"; fi
        exec {REKEY_FD}>&-; return 1
    fi
    if [ "$i" = 0 ]; then
        off=$(con_size "$d"); con_send "$user"$'\r'
        if ! i=$(con_expect "$d" "$off" "$REKEY_W" 0 '[Pp]assword: *$' "$SH_PROMPT" 'incorrect'); then
            REKEY_WHY="no shell prompt after the login name in ${REKEY_W} s"; exec {REKEY_FD}>&-; return 1
        fi
        # a password prompt is never answered (driver/docs/x2-ssh-key.md: never
        # type a password on the console); an empty line ends it
        if [ "$i" = 0 ]; then
            con_send $'\r'
            REKEY_WHY="the console login asks for a password (X2C_CONSOLE_USER); no password is typed on the console (driver/docs/x2-ssh-key.md)"; exec {REKEY_FD}>&-; return 1
        fi
        [ "$i" = 1 ] || { REKEY_WHY="the console login was refused or did not answer (X2C_CONSOLE_USER)"; exec {REKEY_FD}>&-; return 1; }
    fi
    # a shell: echo off, the lines as base64 in chunks of 256 (no flow control
    # on the UART) under /tmp (the tmpfs), appended where the live file lacks
    # them; a computed end marker; then the shell is left (never left open)
    b64=$(base64 -w0 < "$d/keys")
    n=$((RANDOM + 1000))
    if con_cmd "$d" "stty -echo" && con_cmd "$d" "rm -f /tmp/.yk-ak.b64"; then
        for ((k = 0; k < ${#b64}; k += 256)); do
            con_cmd "$d" "printf %s ${b64:k:256} >> /tmp/.yk-ak.b64" || { REKEY_WHY="no shell prompt after a key chunk in ${REKEY_W} s"; break; }
        done
    else
        REKEY_WHY="no shell prompt after 'stty -echo' in ${REKEY_W} s"
    fi
    if [ -z "$REKEY_WHY" ]; then
        off=$(con_size "$d")
        con_send "umask 077; r=fail; mkdir -p ~/.ssh && touch ~/.ssh/authorized_keys && base64 -d /tmp/.yk-ak.b64 > /tmp/.yk-ak.add && { while IFS= read -r l; do grep -qxF -- \"\$l\" ~/.ssh/authorized_keys || printf '%s\\n' \"\$l\" >> ~/.ssh/authorized_keys; done < /tmp/.yk-ak.add; r=ok; }; rm -f /tmp/.yk-ak.b64 /tmp/.yk-ak.add; echo YKRK-\$r-\$(($n + 1))"$'\r'
        i=$(con_expect "$d" "$off" "$REKEY_W" 0 "YKRK-ok-$((n + 1))" "YKRK-fail-$((n + 1))") || i=x
        case $i in
        0) ;;
        1) REKEY_WHY="the key command failed on the board (mkdir, base64 or the append)" ;;
        *) REKEY_WHY="no end marker of the key command in ${REKEY_W} s" ;;
        esac
    fi
    con_send "stty echo"$'\r'
    con_send "exit"$'\r'
    exec {REKEY_FD}>&-
    [ -z "$REKEY_WHY" ]
}
# ssh_probe: one bounded login (BatchMode); its stderr in PROBE_ERR. It runs the
# ssh found before the guard (X2C_REAL_SSH): a refusal here is what the shim
# repairs, so it must not stop board.sh through ssh_guard
ssh_probe() {
    PROBE_ERR=$(timeout -k 5 15 "${X2C_REAL_SSH:-ssh}" -o BatchMode=yes -o ConnectTimeout=5 "$X2C_PING_SSH" true < /dev/null 2>&1 > /dev/null)
}
# ping_shim_main KD [ping args]: the ping board.sh's return check calls in this
# mode. 0: ssh logs in (the key put back first when sshd answered "Permission
# denied"), or the dialogs gave up (board.sh's ssh then meets the refusal and
# ssh_guard stops the run, exit 6). 1: no answer, or a failed dialog with
# dialogs left.
ping_shim_main() {
    local d=$1 f
    if ssh_probe; then rm -f "$d/rekey.fails"; exit 0; fi
    case $PROBE_ERR in *"Permission denied"*) ;; *) exit 1 ;; esac
    [ ! -e "$d/rekey.gaveup" ] || exit 0
    if rekey "$d"; then
        if ssh_probe; then
            rm -f "$d/rekey.fails"
            echo $(($(cat "$d/rekey.done" 2> /dev/null || echo 0) + 1)) > "$d/rekey.done"
            rk_log "$d" "after a reset: ssh refused the key; the saved key lines are back through the console and ssh logs in"
            exit 0
        fi
        REKEY_WHY="the key lines are back but ssh still refuses (the saved authorized_keys did not hold this machine's key?)"
    fi
    f=$(($(cat "$d/rekey.fails" 2> /dev/null || echo 0) + 1))
    echo "$f" > "$d/rekey.fails"
    rk_log "$d" "after a reset: ssh refused the key; console dialog $f of $REKEY_TRIES failed: $REKEY_WHY"
    # not back yet while dialogs are left: answering "up" would make board.sh's
    # ssh meet the refusal, and ssh_guard stops board.sh at the first one
    [ "$f" -ge "$REKEY_TRIES" ] || exit 1
    echo "$REKEY_WHY" > "$d/rekey.gaveup"
    rk_log "$d" "gave up after $f dialogs: board.sh's ssh meets the refusal and ssh_guard stops the run"
    exit 0
}
# console_relay: the console on stdin/stdout, from BOARD_UART (X2C_CONSOLE_CMD's default)
console_relay() {
    local t pty p c i
    case ${BOARD_UART:-} in
    rfc2217://*)
        t=$(mktemp "${TMPDIR:-/tmp}/x2c-pty.XXXXXX") || exit 3
        python3 -I "$HERE/../uart_rfc2217.py" pty "$BOARD_UART" --baud 115200 > "$t" & p=$!
        for ((i = 0; i < 75; i++)); do pty=$(head -1 "$t"); [ -n "$pty" ] && break; kill -0 $p 2> /dev/null || break; sleep 0.2; done
        rm -f "$t"
        [ -n "$pty" ] || { kill $p 2> /dev/null; echo "x2-common: the console bridge gave no pty in 15 s" >&2; exit 3; }
        cat "$pty" & c=$!
        cat > "$pty"; kill $c $p 2> /dev/null ;;
    /dev/*)
        stty -F "$BOARD_UART" 115200 raw -echo || exit 3
        cat "$BOARD_UART" & c=$!
        cat > "$BOARD_UART"; kill $c 2> /dev/null ;;
    *:*)
        exec python3 -I -c '
import os, select, socket, sys
h, _, p = sys.argv[1].rpartition(":")
s = socket.create_connection((h, int(p)), 10)
while True:
    r, _, _ = select.select([s, 0], [], [])
    if s in r:
        d = s.recv(4096)
        if not d:
            break
        os.write(1, d)
    if 0 in r:
        d = os.read(0, 4096)
        if not d:
            break
        s.sendall(d)' "$BOARD_UART" ;;
    *) echo "x2-common: BOARD_UART is not rfc2217://host:port, host:port or a device: no console to type on" >&2; exit 2 ;;
    esac
}
# rekey_start KD: keys saved, the console held, the shim on PATH, one dialog;
# exit 2 (nothing run on the board) when any of it fails
REKEY_KD=
rekey_start() {
    local d=$1 cmd
    rm -rf "$d" && mkdir -p "$d" && chmod 700 "$d" || die "cannot create $d"
    REKEY_KD=$d
    timeout -k 5 30 ssh -o BatchMode=yes -o ConnectTimeout=10 "$BOARD_HOST" 'cat ~/.ssh/authorized_keys' < /dev/null 2> /dev/null |
        grep -avE '^[[:space:]]*(#|$)' > "$d/keys"
    [ -s "$d/keys" ] || die "X2C_REKEY: cannot read the board's authorized_keys over ssh (BOARD_HOST) before the run: the key to put back after the reset is unknown; nothing was run on the board"
    chmod 600 "$d/keys"
    mkfifo "$d/in" && : > "$d/console.log" || die "cannot create the console files in $d"
    cmd=${X2C_CONSOLE_CMD:-$(printf 'bash %q --console-relay' "$HERE/x2-common.sh")}
    setsid bash -c 'exec 3<> "$1"; exec bash -c "$2" <&3 >> "$3" 2>> "$4"' _ "$d/in" "$cmd" "$d/console.log" "$d/console.err" &
    echo $! > "$d/holder.pid"
    printf '#!/bin/bash\n# x2-common ping shim: ssh stands in for ping; a refused key is put back through the console\nexec bash %q --ping-shim %q "$@"\n' "$HERE/x2-common.sh" "$d" > "$d/ping"
    chmod +x "$d/ping"
    X2C_REAL_SSH=$(command -v ssh) || X2C_REAL_SSH=ssh
    export X2C_REAL_SSH X2C_PING_SSH=$BOARD_HOST X2C_CONSOLE_USER=${X2C_CONSOLE_USER:-root} X2C_CONSOLE_WAIT_S=$REKEY_W X2C_REKEY_TRIES=$REKEY_TRIES PATH=$d:$PATH
    rekey "$d" || die "X2C_REKEY: the console key dialog does not work before the run: $REKEY_WHY; nothing was run on the board"
    rk_log "$d" "before the run: $(wc -l < "$d/keys") key line(s) saved; the console login and the key command work"
    echo "x2-common: X2C_REKEY: $(wc -l < "$d/keys") key line(s) saved; after each reset a refused key is put back through the console"
}
# rekey_stop: the console relay ended, the saved keys removed (EXIT)
rekey_stop() {
    [ -n "$REKEY_KD" ] || return 0
    [ -f "$REKEY_KD/holder.pid" ] && kill -TERM -- -"$(cat "$REKEY_KD/holder.pid")" 2> /dev/null
    rm -f "$REKEY_KD/keys"
}
# rekey_report: what the dialogs did, for the log and the caller
rekey_report() {
    [ -n "$REKEY_KD" ] || return 0
    local n; n=$(cat "$REKEY_KD/rekey.done" 2> /dev/null || echo 0)
    echo "x2-common: X2C_REKEY: the key was put back through the console after $n reset(s)"
    [ ! -f "$REKEY_KD/rekey.gaveup" ] || echo "x2-common: X2C_REKEY: ssh did not return after a reset: the console key dialog gave up: $(cat "$REKEY_KD/rekey.gaveup")"
}

# ---- the self-test ---------------------------------------------------------------
self_test() {
    local fail=0 T S R out rc sha
    ok() { printf '  ok    %s\n' "$1"; }
    bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
    T=$(mktemp -d "${TMPDIR:-/tmp}/x2common-self.XXXXXX") || exit 2
    trap 'rm -rf "$T"' EXIT
    S=$T/stub R=$T/repo
    mkdir -p "$S" "$R/tools/cts"
    # the repo: a main with one commit and a side branch commit not on main
    git -C "$R" init -q -b main && git -C "$R" config user.email t@t && git -C "$R" config user.name t
    cp "$HERE/common-tally.py" "$HERE/console-redact.py" "$HERE/common-tree.txt" "$R/tools/cts/"
    echo a > "$R/a"; git -C "$R" add -A; git -C "$R" commit -q -m one
    git -C "$R" update-ref refs/remotes/origin/main HEAD
    sha=$(git -C "$R" rev-parse HEAD)
    git -C "$R" checkout -q -b side; echo b > "$R/b"; git -C "$R" add b; git -C "$R" commit -q -m side
    local off; off=$(git -C "$R" rev-parse HEAD)
    git -C "$R" checkout -q main
    cat > "$S/board.sh" << 'EOF'
#!/bin/bash
# stub: x2 tree <table> <out>; writes what the real one does, with an address in it
echo "board.sh $*" >> "$STUB_LOG"
echo "boot-env ${BOARD_BOOT-unset}" >> "$STUB_LOG"
echo "ping-seen $(head -2 "$(command -v ping)" | tail -1) ssh-to=$X2C_PING_SSH" >> "$STUB_LOG"
out=$4; mkdir -p "$out"; echo rows > "$out/tree.txt"
echo "table-rows $(sed -n 's/^# image \([A-Za-z0-9]*\):.*/\1/p' "$3" | tr '\n' ' ')" >> "$STUB_LOG"
echo "image-dir ${TREE_IMAGE_DIR##*/} $(ls "$TREE_IMAGE_DIR" | tr '\n' ' ')" >> "$STUB_LOG"
for l in $(sed -n 's/^# image \([A-Za-z0-9]*\):.*/\1/p' "$3"); do
    d=$out/20261128-1200-$l-abcd1234; mkdir -p "$d"
    echo "board=x2 board_measured=Armadillo-X2" > "$d/meta.txt"
    printf 'board: x2\nverdict: board.sh x2 %s rc=0 verdict=done boot=%s row boot_verdict=complete\nrecords:\n' $l "${STUB_BOOT:-${BOARD_BOOT:-kexec-dev}}" > "$d/INDEX.txt"
    if [ $l = GM ]; then
        { echo "glmark2: score 100: 33 scenes ran, 0 failed, 0 unsupported"
          echo "[build] use-vbo=false: FPS: 50 FrameTime: 20.000 ms"
          echo "ssh root@$(printf '%s.%s.%s.%s' 192 0 2 9) /dev/tty$(printf USB3)"; } > "$d/console.txt"
    else echo "gl_test: all: 0 of 3 cases failed (3 passed; 0 timed out)" > "$d/console.txt"; fi
done
EOF
    cat > "$S/west" << 'EOF'
#!/bin/bash
echo "west $*" >> "$STUB_LOG"
d=; while [ $# -gt 0 ]; do [ "$1" = -d ] && d=$2; shift; done
mkdir -p "$d/zephyr"; echo "image ${STUB_MARK-gc_wdog_arm: armed}" > "$d/zephyr/zephyr.bin"
EOF
    printf '#!/bin/bash\necho stub-modules\n' > "$S/modules.sh"
    chmod +x "$S/board.sh" "$S/west" "$S/modules.sh"
    mkdir -p "$T/ws/zephyr" "$T/gm/src"
    echo loader > "$T/kexec_zephyr"; echo record > "$T/snvs_lpgpr"
    local -a E=(env STUB_LOG="$T/log" X2C_REPO="$R" X2C_WORK="$T/work" X2C_RECORDS="$T/records"
        X2C_WEST="$S/west" X2C_MODULES_SH="$S/modules.sh" X2C_BOARD_SH="$S/board.sh" X2_TOOLS="$T"
        ZEPHYR_WS="$T/ws" GLMARK2_SRC="$T/gm" BOARD_HOST=user@host.invalid BOARD_UART=uart.invalid:1)
    : > "$T/log"

    out=$("${E[@]}" bash "$HERE/x2-common.sh" 2>&1); rc=$?
    [ $rc = 2 ] && ok "no arguments: exit 2" || bad "no arguments: rc $rc"
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit 2>&1); rc=$?
    [ $rc = 2 ] && ok "--commit without a value: exit 2" || bad "--commit without a value: rc $rc"
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --bogus 2>&1); rc=$?
    [ $rc = 2 ] && ok "unknown option: exit 2" || bad "unknown option: rc $rc"
    out=$("${E[@]}" ZEPHYR_WS= bash "$HERE/x2-common.sh" --commit "$sha" 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *ZEPHYR_WS* ]]; } && ok "missing ZEPHYR_WS named: exit 2" || bad "missing ZEPHYR_WS: rc $rc: $out"
    out=$("${E[@]}" BOARD_UART= bash "$HERE/x2-common.sh" --commit "$sha" 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *BOARD_UART* ]]; } && ok "missing BOARD_UART named: exit 2" || bad "missing BOARD_UART: rc $rc: $out"
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$off" 2>&1); rc=$?
    { [ $rc = 3 ] && [[ $out == *"not an ancestor"* ]]; } && ok "a commit off main is refused: exit 3" || bad "off-main: rc $rc: $out"
    [ ! -s "$T/log" ] && [ ! -e "$T/work" ] && ok "nothing built or run for the refused commit" || bad "refused commit left traces"
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit nosuchrev 2>&1); rc=$?
    [ $rc = 3 ] && ok "an unknown rev is refused: exit 3" || bad "unknown rev: rc $rc"

    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" --dry-run 2>&1); rc=$?
    { [ $rc = 0 ] && [[ $out == *"dry run"* ]] && [ ! -s "$T/log" ]; } && ok "--dry-run runs nothing" || bad "dry run: rc $rc: $out"

    out=$("${E[@]}" STUB_MARK=none bash "$HERE/x2-common.sh" --commit "$sha" 2>&1); rc=$?
    { [ $rc = 3 ] && [[ $out == *"watchdog marker"* ]] && ! grep -q board.sh "$T/log"; } && ok "an image without the watchdog marker is refused before the board" || bad "no marker: rc $rc: $out"
    rm -rf "$T/work" "$T/records"

    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" 2>&1); rc=$?
    [ $rc = 0 ] || bad "full run: rc $rc: $out"
    local s8=${sha:0:8} rec=$T/records/imx8mp/common-${sha:0:8}
    [ -d "$rec" ] && ok "record directory common-<sha8>" || bad "no $rec"
    local dated; dated=$(ls -d "$T"/records/imx8mp/*-x2-common-"$s8" 2> /dev/null | head -1)
    [[ $dated =~ /[0-9]{8}-[0-9]{4}-x2-common-$s8$ ]] && ok "dated copy <YYYYMMDD-HHMM>-x2-common-<sha8>" || bad "no dated copy: $dated"
    ls -d "$rec"/*-GM-* "$rec"/*-GT-* > /dev/null 2>&1 && [ -f "$rec/tree.txt" ] && ok "layout: tree.txt, GM and GT run directories" || bad "layout"
    local d
    for d in "$rec" "$dated"; do
        grep -qx 'measured-on: armadillo-x2' "$d/measured-on" 2> /dev/null && ok "marker in ${d##*/}" || bad "marker in ${d##*/}"
    done
    grep -q '^\[build\]' "$rec/ms-per-scene.tsv" && grep -q 20.00 "$rec/ms-per-scene.tsv" && ok "ms-per-scene.tsv has the scene's ms/frame" || bad "ms table: $(cat "$rec/ms-per-scene.tsv" 2> /dev/null)"
    ! grep -rqE '192\.0\.2|ttyUSB' "$rec" && ok "console redacted" || bad "console not redacted"
    grep -q "x2 tree" "$T/log" && grep -q "armadillo_x2/mimx8ml8/a53" "$T/log" && ok "board.sh x2 tree, west for the X2 board" || bad "commands: $(cat "$T/log")"
    cmp -s "$T/kexec_zephyr" "$T/work/tree-$s8/driver/tools/kexec-zephyr/kexec_zephyr" && ok "X2_TOOLS' loader is copied into the worktree board.sh reads" || bad "X2_TOOLS not copied"
    grep -q "ping-seen # x2-common ping shim: ssh stands in for ping ssh-to=user@host.invalid" "$T/log" && ok "an unpingable board host: board.sh's return check pings through the ssh shim" || bad "ping shim: $(grep ping-seen "$T/log")"
    ! grep -qE '/boot|fsbla|fip-|metadata|mmcblk|modprobe|insmod|tailscale|sshd' "$T/log" && ok "no boot, eMMC, module, tailscale or sshd command" || bad "forbidden command in log"
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *"exists"* ]]; } && ok "an existing record is never overwritten" || bad "overwrite: rc $rc: $out"
    grep -q "boot-env kexec-dev" "$T/log" && ok "the default boot is kexec-dev (BOARD_BOOT passed to board.sh)" || bad "default boot: $(grep boot-env "$T/log")"
    [ ! -e "$T/records/x2" ] && ok "a default run writes no own record" || bad "default run wrote records/x2"

    # --boot and --own
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" --boot 2>&1); rc=$?
    [ $rc = 2 ] && ok "--boot without a value: exit 2" || bad "--boot without a value: rc $rc"
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" --boot tryboot 2>&1); rc=$?
    [ $rc = 2 ] && ok "--boot with another form: exit 2" || bad "--boot tryboot: rc $rc"
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" --own 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *"--own needs --boot uboot-mmc"* ]]; } && ok "--own alone: exit 2" || bad "--own alone: rc $rc: $out"
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" --own --boot kexec-dev 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *"--own needs --boot uboot-mmc"* ]]; } && ok "--own --boot kexec-dev: exit 2" || bad "--own kexec-dev: rc $rc: $out"
    [ ! -e "$T/records/x2" ] && ok "a refused --own left no record" || bad "refused --own left records/x2"
    : > "$T/log"
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" --boot uboot-mmc --own 2>&1); rc=$?
    [ $rc = 0 ] || bad "--own run: rc $rc: $out"
    local orec=$T/records/x2/common-$s8 odated
    grep -q "boot-env uboot-mmc" "$T/log" && ok "--boot uboot-mmc is BOARD_BOOT of board.sh" || bad "boot env: $(grep boot-env "$T/log")"
    [ -d "$orec" ] && ok "own record records/x2/common-<sha8>" || bad "no $orec"
    odated=$(compgen -G "$T/records/x2/*-x2-common-$s8" | head -1)
    [[ $odated =~ /[0-9]{8}-[0-9]{4}-x2-common-$s8$ ]] && ok "own dated copy" || bad "no own dated copy: $odated"
    for d in "$orec" "$odated"; do
        { grep -qx 'board: armadillo-x2' "$d/board.txt" && grep -qx 'boot: uboot-mmc' "$d/board.txt" && [ ! -e "$d/measured-on" ]; } 2> /dev/null &&
            ok "own marker (board, boot), no measured-on, in ${d##*/}" || bad "own marker in ${d##*/}"
    done
    [ "$(find "$T/records/imx8mp" -mindepth 1 -maxdepth 1 | wc -l)" = 2 ] && ok "--own writes nothing under records/imx8mp (the default run's two directories only)" || bad "--own touched records/imx8mp"
    ! grep -rqE '192\.0\.2|ttyUSB' "$orec" && ok "own record redacted" || bad "own record not redacted"
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" --boot uboot-mmc --own 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *"exists"* ]]; } && ok "--own: an existing record is never overwritten" || bad "--own overwrite: rc $rc"
    # a verdict naming another boot: refused, redacted, no marker, no dated copy
    rm -rf "$T/records" "$T/work"
    out=$("${E[@]}" STUB_BOOT=kexec-dev bash "$HERE/x2-common.sh" --commit "$sha" --boot uboot-mmc --own 2>&1); rc=$?
    { [ $rc = 3 ] && [[ $out == *"does not name boot=uboot-mmc"* ]]; } && ok "a verdict naming another boot: exit 3" || bad "boot mismatch: rc $rc: $out"
    compgen -G "$T/records/x2/*-x2-common-*" > /dev/null && bad "mismatch run wrote a dated copy" || ok "mismatch run: no dated copy"
    { [ ! -e "$T/records/x2/common-$s8/board.txt" ] && [ ! -e "$T/records/x2/common-$s8/measured-on" ]; } && ok "mismatch run: no marker" || bad "mismatch run wrote a marker"
    [ -d "$T/records/x2/common-$s8" ] && ! grep -rqE '192\.0\.2|ttyUSB' "$T/records/x2/common-$s8" && ok "mismatch run: the record is redacted" || bad "mismatch record not redacted"
    rm -rf "$T/records" "$T/work"
    out=$("${E[@]}" STUB_BOOT=uboot-mmc bash "$HERE/x2-common.sh" --commit "$sha" 2>&1); rc=$?
    { [ $rc = 3 ] && [ ! -e "$T/records/imx8mp/common-$s8/measured-on" ]; } && ok "default boot, verdict naming uboot-mmc: exit 3, no marker" || bad "default mismatch: rc $rc"
    rm -rf "$T/records" "$T/work"

    # --rows: one row per board session, each its own record and dated copy
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" --rows 2>&1); rc=$?
    [ $rc = 2 ] && ok "--rows without a value: exit 2" || bad "--rows without a value: rc $rc"
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" --rows gx 2>&1); rc=$?
    [ $rc = 2 ] && ok "--rows with another value: exit 2" || bad "--rows gx: rc $rc"
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" --rows gt --continue 2>&1); rc=$?
    { [ $rc = 2 ] && [[ $out == *"--continue needs --rows gm,gt"* ]]; } && ok "--rows gt --continue: exit 2" || bad "--rows gt --continue: rc $rc: $out"
    : > "$T/log"
    out=$("${E[@]}" GLMARK2_SRC= ZEPHYR_WS= bash "$HERE/x2-common.sh" --commit "$sha" --rows gt --dry-run 2>&1); rc=$?
    { [ $rc = 0 ] && [[ $out == *"rows: GT"* ]] && [[ $out == *"gl_test (GT"* ]] && [[ $out != *glmark2* ]] && [[ $out != *"/GM"* ]] &&
        [[ $out == *"record $T/records/imx8mp/common-$s8-gt"$'\n'* ]] && [[ $out =~ dated\ copy\ $T/records/imx8mp/[0-9]{8}-[0-9]{4}-x2-gt-$s8 ]] &&
        [[ $out == *"img-$s8-gt/GT"* ]] && [[ $out == *"not set (a real run needs them): ZEPHYR_WS"* ]] && [[ $out != *GLMARK2_SRC* ]] && [ ! -s "$T/log" ] && [ ! -e "$T/work" ]; } &&
        ok "--rows gt --dry-run: only the GT build and row, the one-row record paths, nothing run" || bad "--rows gt dry run: rc $rc: $out"
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" --rows gm --dry-run 2>&1); rc=$?
    { [ $rc = 0 ] && [[ $out == *"rows: GM"* ]] && [[ $out == *"glmark2 (GM"* ]] && [[ $out != *gl_test* ]] &&
        [[ $out == *"common-$s8-gm"* ]] && [[ $out == *"-x2-gm-$s8"* ]]; } && ok "--rows gm --dry-run: only the GM build and row" || bad "--rows gm dry run: rc $rc: $out"
    out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" --dry-run 2>&1); rc=$?
    { [ $rc = 0 ] && [[ $out == *"rows: GM GT"* ]] && [[ $out == *"common-$s8"$'\n'* ]] && [[ $out == *"-x2-common-$s8"* ]] &&
        [[ $out == *"tools/cts/common-tree.txt"* ]]; } && ok "default --dry-run: both rows, common-<sha8>, x2-common" || bad "default dry run: rc $rc: $out"
    for r in gt gm; do
        local R8=${r^^} rrec=$T/records/imx8mp/common-$s8-$r rdated other=GT
        [ "$r" = gt ] && other=GM
        : > "$T/log"
        out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" --rows "$r" 2>&1); rc=$?
        [ $rc = 0 ] || bad "--rows $r run: rc $rc: $out"
        rdated=$(compgen -G "$T/records/imx8mp/*-x2-$r-$s8" | head -1)
        [ -d "$rrec" ] && [[ $rdated =~ /[0-9]{8}-[0-9]{4}-x2-$r-$s8$ ]] && ok "--rows $r: common-<sha8>-$r and <YYYYMMDD-HHMM>-x2-$r-<sha8>" || bad "--rows $r dirs: $rrec $rdated"
        { grep -q "table-rows $R8 \$" "$T/log" && grep -q "image-dir img-$s8-$r $R8 $R8.built $R8.log \$" "$T/log"; } &&
            ok "--rows $r: board.sh gets a one-row table and only the $R8 image" || bad "--rows $r board.sh: $(grep -E 'table|image-dir' "$T/log")"
        [ "$(grep -c '^west ' "$T/log")" = 1 ] && ok "--rows $r: one west build" || bad "--rows $r builds: $(grep '^west' "$T/log")"
        { ls -d "$rrec"/*-"$R8"-* > /dev/null 2>&1 && ! ls -d "$rrec"/*-"$other"-* > /dev/null 2>&1; } && ok "--rows $r: only the $R8 run directory" || bad "--rows $r runs: $(ls "$rrec")"
        for d in "$rrec" "$rdated"; do
            { grep -qx 'measured-on: armadillo-x2' "$d/measured-on" && [ -s "$d/tally.txt" ] && [ -f "$d/x2-common.log" ]; } 2> /dev/null &&
                ok "--rows $r: measured-on, tally.txt, x2-common.log in ${d##*/}" || bad "--rows $r files in ${d##*/}: $(ls "$d" 2> /dev/null)"
            if [ "$r" = gm ]; then grep -q 20.00 "$d/ms-per-scene.tsv" 2> /dev/null && ok "--rows gm: ms-per-scene.tsv in ${d##*/}" || bad "--rows gm: no ms table in ${d##*/}"
            else [ ! -e "$d/ms-per-scene.tsv" ] && ok "--rows gt: no ms-per-scene.tsv in ${d##*/}" || bad "--rows gt wrote an ms table"; fi
        done
        ! grep -rqE '192\.0\.2|ttyUSB' "$rrec" && ok "--rows $r: redacted" || bad "--rows $r not redacted"
        out=$("${E[@]}" bash "$HERE/x2-common.sh" --commit "$sha" --rows "$r" 2>&1); rc=$?
        { [ $rc = 2 ] && [[ $out == *exists* ]]; } && ok "--rows $r: an existing record is never overwritten" || bad "--rows $r overwrite: rc $rc"
    done
    [ ! -e "$T/records/imx8mp/common-$s8" ] && ok "one-row runs write no common-<sha8> record" || bad "one-row run wrote common-<sha8>"
    rm -rf "$T/records" "$T/work"
    if grep -rqE '[0-9]+\.[0-9]+\.[0-9]+\.[0-9]+' "$HERE/x2-common.sh"; then bad "an address-like token in the script"; else ok "no address in the script"; fi
    [ $fail = 0 ] && echo "x2-common --self-test: all ok" || echo "x2-common --self-test: $fail failed"
    [ $fail = 0 ]
    exit $?
}

# one_row_table TABLE LABEL > table: TABLE's comment-free form with only the row LABEL
# (its '# image LABEL:' line and the line under it)
one_row_table() {
    awk -v want="$2" '
        /^# image [A-Za-z0-9]+:/ { l = $3; sub(/:$/, "", l); keep = (l == want); if (keep) { print; n++ } next }
        /^[[:space:]]*(#|$)/ { next }
        keep { print; keep = 0 }
        END { exit n == 1 ? 0 : 1 }' "$1"
}

# ---- arguments --------------------------------------------------------------------
COMMIT= DRY=0 CONT=0 BOOT=kexec-dev OWN=0 ROWS=gm,gt
while [ $# -gt 0 ]; do
    case $1 in
    --self-test) [ $# -eq 1 ] || usage; self_test ;;
    --ssh-guard) [ $# -eq 2 ] || usage; ssh_guard "$2"; exit $? ;;
    --ping-shim) [ $# -ge 2 ] || usage; shift; ping_shim_main "$@" ;;
    --console-relay) [ $# -eq 1 ] || usage; console_relay; exit $? ;;
    --commit) [ $# -ge 2 ] || die "--commit needs a revision"; COMMIT=$2; shift 2 ;;
    --rows)
        [ $# -ge 2 ] || die "--rows needs gm, gt or gm,gt"
        case $2 in gm | gt) ROWS=$2 ;; gm,gt | gt,gm) ROWS=gm,gt ;; *) die "--rows: '$2' is not gm, gt or gm,gt" ;; esac
        shift 2 ;;
    --boot)
        [ $# -ge 2 ] || die "--boot needs kexec-dev or uboot-mmc"
        case $2 in kexec-dev | uboot-mmc) BOOT=$2 ;; *) die "--boot: '$2' is not kexec-dev or uboot-mmc" ;; esac
        shift 2 ;;
    --own) OWN=1; shift ;;
    --dry-run) DRY=1; shift ;;
    --continue) CONT=1; shift ;;
    -h | --help) sed -n '5,/^set -uo pipefail/p' "$0" | sed '$d'; exit 0 ;;
    *) usage ;;
    esac
done
[ -n "$COMMIT" ] || usage
[ "$OWN" = 0 ] || [ "$BOOT" = uboot-mmc ] ||
    die "--own needs --boot uboot-mmc: kexec-dev is a development form and makes no own rows"
# LABELS: the rows of this run; ROW: the one row's name (gm or gt), empty for both
case $ROWS in gm) LABELS=GM ROW=gm ;; gt) LABELS=GT ROW=gt ;; *) LABELS="GM GT" ROW= ;; esac
[ "$CONT" = 0 ] || [ -z "$ROW" ] ||
    die "--continue needs --rows gm,gt: a one-row run has no second row to continue (move its record away and run the row again)"
case ${X2C_REKEY:-0} in 0 | '') REKEY=0 ;; 1) REKEY=1 ;; *) die "X2C_REKEY='$X2C_REKEY': 1 (the key put back through the console after each reset) or 0" ;; esac
for v in X2C_CONSOLE_WAIT_S X2C_REKEY_TRIES; do
    case ${!v:-1} in '' | *[!0-9]* | 0) die "$v='${!v}': whole seconds or tries, not 0" ;; esac
done
# the console: BOARD_UART (board.sh's, or x2-common's relay of it with X2C_REKEY=1), or X2C_CONSOLE_CMD
CON=BOARD_UART
[ "$REKEY" = 1 ] && [ -n "${X2C_CONSOLE_CMD:-}" ] && CON=
NEED="ZEPHYR_WS BOARD_HOST $CON"
[ "$ROW" = gt ] || NEED="ZEPHYR_WS GLMARK2_SRC BOARD_HOST $CON"
MISSING=
for v in $NEED; do
    [ -n "${!v:-}" ] && continue
    [ "$DRY" = 1 ] || die "set $v (the environment names the machine; see the header)"
    MISSING="$MISSING $v"
done

# ---- the commit: an ancestor of origin/main, or refused -----------------------------
SHA=$(git -C "$REPO" rev-parse --verify -q "$COMMIT^{commit}") || die "refused: no commit $COMMIT in $REPO" 3
git -C "$REPO" rev-parse --verify -q "$MAIN_REF^{commit}" > /dev/null ||
    die "refused: no $MAIN_REF in $REPO, cannot show that $COMMIT is on it" 3
git -C "$REPO" merge-base --is-ancestor "$SHA" "$MAIN_REF" ||
    die "refused: $SHA is not an ancestor of $MAIN_REF (only images from a commit on main run on the board)" 3
S8=$(git -C "$REPO" rev-parse --short=8 "$SHA")
WORK=${X2C_WORK:-$REPO/build/x2-common}
RECS=${X2C_RECORDS:-$REPO/records}
if [ "$OWN" = 1 ]; then RD=$RECS/x2; else RD=$RECS/imx8mp; fi
REC=$RD/common-$S8${ROW:+-$ROW}
DATED=$RD/$(date +%Y%m%d-%H%M)-x2-${ROW:-common}-$S8
WT=$WORK/tree-$S8
IMGS=$WORK/img-$S8${ROW:+-$ROW}
# board.sh's table: the worktree's common-tree.txt, or a one-row copy of it
TABLE=$WT/tools/cts/common-tree.txt
[ -z "$ROW" ] || TABLE=$WORK/common-tree-$S8-$ROW.txt
BOARD_SH=${X2C_BOARD_SH:-$WT/tools/board.sh}
WEST=${X2C_WEST:-west}

if [ "$DRY" = 1 ]; then
    echo "x2-common: dry run: $S8 ($SHA) is on $MAIN_REF"
    echo "  rows: $LABELS"
    echo "  worktree $WT"
    for l in $LABELS; do echo "  image $IMGS/$l"; done
    echo "  record $REC"
    echo "  dated copy $DATED"
    for l in $LABELS; do
        if [ $l = GM ]; then echo "  west build -b $ZBOARD glmark2 (GM; CONFIG_GC_BOARD_WDOG_SELF_ARM=y)"
        else echo "  west build -b $ZBOARD gl_test (GT; CONFIG_GC_BOARD_WDOG_SELF_ARM=y)"; fi
    done
    [ -z "$ROW" ] || echo "  table $TABLE: the $LABELS row of tools/cts/common-tree.txt only"
    echo "  BOARD_BOOT=$BOOT TREE_IMAGE_DIR=$IMGS board.sh x2 tree ${TABLE#"$WT"/} $REC"
    if [ "$REKEY" = 1 ]; then
        echo "  X2C_REKEY=1: ssh $BOARD_HOST 'cat ~/.ssh/authorized_keys' (saved under $WORK/rekey-$S8${ROW:+-$ROW}, removed at the end);"
        echo "    the console held by x2-common (${X2C_CONSOLE_CMD:+X2C_CONSOLE_CMD}${X2C_CONSOLE_CMD:-a relay of BOARD_UART}), board.sh reads it as X2_CONSOLE_LOG (no BOARD_UART);"
        echo "    one console login and key dialog before the run; after each reset a refused key is put back the same way"
        echo "    (each console step <= $REKEY_W s, <= $REKEY_TRIES dialogs in a row)"
    fi
    [ -z "$MISSING" ] || echo "  not set (a real run needs them):$MISSING"
    [ "$CONT" = 0 ] || echo "  --continue: the images and the record of the earlier run are reused, its finished rows skipped"
    exit 0
fi
if [ "$CONT" = 1 ]; then
    if [ ! -f "$REC/tree.txt" ]; then
        if [ "$OWN" = 1 ]; then other=$RECS/imx8mp/common-$S8; else other=$RECS/x2/common-$S8; fi
        [ ! -f "$other/tree.txt" ] || die "--continue: no earlier record $REC; $other was made with the other --own setting and is not continued"
        die "--continue: no earlier record $REC (tree.txt) to continue"
    fi
    continue_check "$REC" "$BOOT" "$OWN"
    for l in GM GT; do
        { [ -s "$IMGS/$l/zephyr/zephyr.bin" ] && grep -q '^[A-Z]* rc=0 ' "$IMGS/$l.built" 2> /dev/null; } ||
            die "--continue: no built $l image in $IMGS (a rebuilt image would not be the one the record ran)"
    done
else
    [ ! -e "$REC" ] || die "$REC exists: a run never overwrites a record, move it away (or --continue a console-only one)"
fi

# ---- the worktree and the images (one per row) -----------------------------------------------
mkdir -p "$WORK" || die "cannot create $WORK"
git -C "$REPO" worktree prune
if [ ! -e "$WT" ]; then
    git -C "$REPO" worktree add --detach -q "$WT" "$SHA" || die "cannot check out $S8 into $WT"
fi
[ "$(git -C "$WT" rev-parse HEAD)" = "$SHA" ] || die "$WT is not at $S8: remove it and run again"
[ -z "$(git -C "$WT" status --porcelain --untracked-files=no)" ] || die "tracked changes in $WT: the image would not be $S8"
[ -n "${WEST_VENV:-}" ] && PATH=$WEST_VENV/bin:$PATH
export ZEPHYR_BASE=$ZEPHYR_WS/zephyr
MODS=$("${X2C_MODULES_SH:-$HERE/zephyr-modules.sh}" "$ZEPHYR_WS") || die "zephyr-modules.sh failed"
mkdir -p "$IMGS" || die "cannot create $IMGS"
build() { # LABEL SAMPLE
    local b=$IMGS/$1
    if [ "$CONT" = 1 ]; then
        grep -aqF "$MARKER" "$b/zephyr/zephyr.bin" || die "refused: the $1 image has no watchdog marker '$MARKER'" 3
        echo "x2-common: --continue: the $1 image of the earlier run ($(cut -d' ' -f3 "$b.built"))"
        return 0
    fi
    rm -rf "$b"
    echo "x2-common: west build $2 for $ZBOARD (log $b.log)"
    (cd "$ZEPHYR_WS" && "$WEST" build -p always -b "$ZBOARD" -d "$b" "$WT/driver/samples/zephyr/$2" -- \
        "-DZEPHYR_MODULES=$MODS" "-DYAKOGL_DIR=$WT" -DCONFIG_GC_BOARD_WDOG_SELF_ARM=y \
        ${3:+"$3"}) > "$b.log" 2>&1 < /dev/null || die "build of $1 failed ($b.log)" 4
    [ -s "$b/zephyr/zephyr.bin" ] || die "build of $1 left no image ($b.log)" 4
    grep -aqF "$MARKER" "$b/zephyr/zephyr.bin" || die "refused: the $1 image has no watchdog marker '$MARKER'" 3
    echo "$1 rc=0 sha256=$(sha256sum "$b/zephyr/zephyr.bin" | cut -d' ' -f1) build=none" > "$b.built"
}
for l in $LABELS; do
    if [ $l = GM ]; then build GM glmark2 "-DGLMARK2_SRC=$GLMARK2_SRC"; else build GT gl_test; fi
done
if [ -n "$ROW" ]; then
    one_row_table "$WT/tools/cts/common-tree.txt" "$LABELS" > "$TABLE" ||
        die "the worktree's tools/cts/common-tree.txt has no single '# image $LABELS:' row"
fi

# ---- the run -----------------------------------------------------------------------
# board.sh of the commit's own worktree; no stale selector, no tree diff, no
# watchdog override leaks in from the caller
TOOLS=${X2_TOOLS:-$WT/driver/tools/kexec-zephyr}
# a board.sh older than X2_TOOLS (dfabc888's) takes the two tools from its own
# checkout only: copy them there (untracked; the images are already built)
if [ "$TOOLS" != "$WT/driver/tools/kexec-zephyr" ]; then
    mkdir -p "$WT/driver/tools/kexec-zephyr" && cp "$TOOLS/kexec_zephyr" "$TOOLS/snvs_lpgpr" "$WT/driver/tools/kexec-zephyr/" ||
        die "cannot copy kexec_zephyr and snvs_lpgpr from X2_TOOLS into $WT"
fi
mkdir -p "$RD" || die "cannot create $RD"
# X2C_REKEY=1: x2-common holds the console; board.sh reads it as a file
CONENV=()
if [ "$REKEY" = 1 ]; then
    trap rekey_stop EXIT
    rekey_start "$WORK/rekey-$S8${ROW:+-$ROW}"
    CONENV=(-u BOARD_UART X2_CONSOLE_LOG="$REKEY_KD/console.log")
else
    ping_shim "$WORK/ping-shim"
fi
GUARD=$WORK/ssh-guard
if ssh_guard "$GUARD"; then PATH=$GUARD:$PATH; else GUARD=; fi
echo "x2-common: board.sh x2 tree ${TABLE##*/} $REC (rows $LABELS, BOARD_BOOT=$BOOT)"
# bash -c: board.sh's pid into the guard's pid file (env and bash exec it)
bash -c '[ -z "$0" ] || echo $$ > "$0"; exec "$@"' "${GUARD:+$GUARD/pid}" \
    env -u TREE_PREV -u TREE_IMAGE -u TREE_ROWS -u SEL -u NETBOOT_NO_WATCHDOG "${CONENV[@]}" BOARD_BOOT="$BOOT" TREE_IMAGE_DIR="$IMGS" X2_TOOLS="$TOOLS" \
    "$BOARD_SH" x2 tree "$TABLE" "$REC" < /dev/null 2>&1 | tee "$RD/.x2-common-$S8${ROW:+-$ROW}.log"
rc=${PIPESTATUS[0]}
rekey_report | tee -a "$RD/.x2-common-$S8${ROW:+-$ROW}.log"
if [ -n "$GUARD" ] && [ -s "$GUARD/refused" ]; then
    if [ -d "$REC" ]; then
        cat "$RD/.x2-common-$S8${ROW:+-$ROW}.log" >> "$REC/x2-common.log" && rm -f "$RD/.x2-common-$S8${ROW:+-$ROW}.log"
        redact_rec "$REC"
    fi
    die "$(head -n1 "$GUARD/refused") (board.sh stopped, rc $rc; a partial record, if any, is in $REC; no later row was run)" 6
fi
if [ -d "$REC" ]; then
    if [ "$CONT" = 1 ] && [ -f "$REC/x2-common.log" ]; then
        { echo "=== x2-common --continue $(date '+%F %T')"; cat "$RD/.x2-common-$S8${ROW:+-$ROW}.log"; } >> "$REC/x2-common.log" &&
            rm -f "$RD/.x2-common-$S8${ROW:+-$ROW}.log"
    else
        mv "$RD/.x2-common-$S8${ROW:+-$ROW}.log" "$REC/x2-common.log"
    fi
    console_only_mark "$REC"
    # every run (console-only ones too) must say it ran with the boot asked for
    if ! check_boot "$REC" "$BOOT"; then
        redact_rec "$REC"
        rm -f "$REC/measured-on" "$REC/board.txt"
        die "refused: a verdict line in $REC does not name boot=$BOOT (INDEX.txt of a GM/GT run); the record is redacted, with no marker and no dated copy" 3
    fi
fi
# ssh gone after a reset (rc 5): the record from the console when it has every row
if [ "$rc" = 5 ] && [ -n "$ROW" ] && row_ok "$REC" "$LABELS"; then
    rc=0
    echo "x2-common: board.sh rc=5 (ssh did not return after the reset); the $LABELS row is done or finished from the console"
elif [ "$rc" = 5 ] && [ -z "$ROW" ] && row_ok "$REC" GM; then
    if row_ok "$REC" GT; then
        rc=0
        echo "x2-common: board.sh rc=5 (ssh did not return after a reset); every row is done or finished from the console"
    elif [ -z "$(last_run "$REC" GT)" ]; then
        finish_record "$REC" "" > /dev/null 2>&1
        die "GM finished from the console, GT not run (ssh did not return after GM's reset): once ssh answers the board again, run again with --continue; the record so far is $REC (no dated copy yet)" 5
    fi
fi
[ "$rc" = 0 ] || { [ -d "$REC" ] && finish_record "$REC" "$DATED" > /dev/null 2>&1; die "board.sh x2 tree rc=$rc: a partial record, if any, is in $REC" "$rc"; }
finish_record "$REC" "$DATED"
echo "x2-common: record $REC"
echo "x2-common: dated copy $DATED"
if [ "$OWN" = 1 ]; then echo "x2-common: the Armadillo-X2's own record, boot $BOOT"
else echo "x2-common: measured on the Armadillo-X2 (stands in for the Verdin i.MX8MP)"; fi
