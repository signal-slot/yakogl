#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: driver/tools/kexec-zephyr/board_lock.sh tools/* tools/*/boot-config.sh
# gate-reads: tools/*/glmark2-pictures.txt tools/*/imx8mp-glmark2-record-check.py
# gate-reads: tools/*/testdata/** tools/*/x2-glmark2-pictures-selftest.sh
# gate-reads: tools/*/x2-glmark2-pictures.sh tools/cts/testdata/x2-glmark2-pictures/**
#
#   tools/cts/x2-glmark2-pictures-selftest.sh
#
# Host-only checks of tools/cts/x2-glmark2-pictures.sh with a stub west,
# zephyr-modules.sh, board.sh, ssh and screenshot command, in a scratch git
# repository under $TMPDIR. The stub board.sh writes a run directory whose
# console.txt is the fixture tools/cts/testdata/x2-glmark2-pictures/console.txt
# with the scene's line of pictures.txt and the 'board: holding' line; the
# records it leads to are judged by tools/cts/imx8mp-glmark2-record-check.py.
# The stub ssh answers the script's hdmi-check with the board's HDMI connectors
# the test asks for (STUB_HDMI_*): a connected one with an edid, a connector
# that is not connected, an empty edid, no connector, and a board that does not
# answer. No board, no network, no real build; nothing outside the scratch
# directory is written.
#
# Row to add to tools/check.sh later (not added here: another plan owns it):
#   tools/cts/x2-glmark2-pictures-selftest.sh, with the other
#   tools/cts/*-selftest.sh host-script rows.
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
REAL=$(cd "$HERE/../.." && pwd)
SCRIPT=$HERE/x2-glmark2-pictures.sh
FIX=$HERE/testdata/x2-glmark2-pictures
CHECK=$HERE/imx8mp-glmark2-record-check.py
fail=0
ok()  { printf '  ok    %s\n' "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
check()  { case "$3" in *"$2"*) ok "$1" ;; *) bad "$1: wanted '$2' in: $3" ;; esac; }
absent() { case "$3" in *"$2"*) bad "$1: found '$2' in: $3" ;; *) ok "$1" ;; esac; }
rc_is()  { if [ "$2" = "$3" ]; then ok "$1"; else bad "$1: rc $3, wanted $2"; fi; }
# has NAME ERE TEXT: a line of TEXT matches ERE
has() { if grep -qE -- "$2" <<< "$3"; then ok "$1"; else bad "$1: wanted /$2/ in: $3"; fi; }
is() { if [ "$2" = "$3" ]; then ok "$1"; else bad "$1: '$3', wanted '$2'"; fi; }

T=$(mktemp -d "${TMPDIR:-/tmp}/x2gp-selftest.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
# nothing of the operator's environment reaches the script
unset BOARD_HOST BOARD_UART BOARD_BOOT SEL NETBOOT_NO_WATCHDOG X2_SHOT_CMD X2_SHOT_WAIT \
    X2_STOP_CONTAINERS X2_STOP_APPS ZEPHYR_WORKSPACE WEST_VENV ZEPHYR_VENV ZEPHYR_SDK_INSTALL_DIR \
    X2P_SSH X2P_SSH_HOST X2P_T_HDMI
export STUB_LOG=$T/stub.log FIX
: > "$STUB_LOG"

# ---- the stubs ------------------------------------------------------------------
S=$T/stub
mkdir -p "$S"
cat > "$S/west" <<'EOF'
#!/bin/bash
# stub west: one argument a line in the log; the image and .config a build
# would leave. CMake's -D: an unescaped ';' splits the value (only the first
# part reaches Kconfig), '\;' is a ';'. A build path with ':' fails as cargo
# does (LD_LIBRARY_PATH).
{ echo "west-argv-begin"; printf '%s\n' "$@"; echo "west-argv-end"; } >> "$STUB_LOG"
d= args=
for a in "$@"; do
    case $prev in -d) d=$a ;; esac
    case $a in -DCONFIG_GLMARK2_ARGS=*) args=${a#-DCONFIG_GLMARK2_ARGS=} ;; esac
    prev=$a
done
case $d in *:*) echo "error: failed to join paths from \$LD_LIBRARY_PATH: path segment contains separator" >&2; exit 1 ;; esac
v=$(printf '%s' "$args" | sed 's/\\;/\x01/g; s/;.*//; s/\x01/;/g')
case $v in \"*\") ;; *) v="\"${v#\"}\"" ;; esac
mkdir -p "$d/zephyr" "$d/cargo-drivers"
echo "CONFIG_GLMARK2_ARGS=$v" > "$d/zephyr/.config"
if [ -n "${STUB_NO_MARKER-}" ]; then printf 'image %s' "$args" > "$d/zephyr/zephyr.bin"
else printf 'image gc_wdog_arm: armed %s' "$args" > "$d/zephyr/zephyr.bin"; fi
EOF
cat > "$S/modules.sh" <<'EOF'
#!/bin/bash
echo stub-modules
EOF
cat > "$S/deps-env.sh" <<'EOF'
#!/bin/bash
exit 0
EOF
cat > "$S/board.sh" <<'EOF'
#!/bin/bash
# stub board.sh x2 run: logs its arguments and environment; writes the run
# directory board.sh names <logdir>/<YYYYMMDD-HHMM>-<name>-<image sha8> with
# meta.txt and a console.txt made from the fixture
echo "board args=$* STOP=${X2_STOP_CONTAINERS-unset} BOOT=${BOARD_BOOT-unset} SEL=${SEL-unset} NNW=${NETBOOT_NO_WATCHDOG-unset} UART=${BOARD_UART+set}" >> "$STUB_LOG"
if [ "$1" = --dry-run ]; then echo "DRY host\$ board.sh x2 run (stub)"; exit 0; fi
img=$3 logdir=$4 name=$5
nn=$((10#${name:2:2}))
rd=$logdir/${STUB_STAMP:-$(date +%Y%m%d-%H%M)}-$name-$(sha256sum "$img" | cut -c1-8)
# as board.sh: a record is never overwritten
[ -e "$rd" ] && { echo "board.sh: $rd exists: a record is never overwritten" >&2; exit 3; }
mkdir -p "$rd"
printf '%s\n' board=x2 "board_measured=Armadillo-X2 (i.MX 8M Plus, GC7000UL), stands in for the Verdin iMX8MP" boot=kexec-dev > "$rd/meta.txt"
pic=$(grep -v '^#' "$FIX/pictures.txt" | sed -n "${nn}p")
grep -v '^#' "$FIX/console.txt" | while IFS= read -r line; do
    [ "$line" = "@PICTURE@" ] && line=$pic
    case $line in "board: holding"*) [ "${STUB_NO_HOLD-}" = "$nn" ] && continue ;; esac
    case $line in "glmark2-picture:"*) [ "${STUB_NO_PICTURE-}" = "$nn" ] && continue ;; esac
    printf '%(%H:%M:%S)T %s\n' -1 "$line" >> "$rd/console.txt"
done
# the hold: wait for the screenshot when the test takes one
# a board.sh that never ends (a blocking call), or one that leaves a child
# holding its output behind (a console capture it did not stop)
[ "${STUB_HANG-}" = "$nn" ] && exec -a x2p-selftest-hang sleep 600
[ "${STUB_ORPHAN-}" = "$nn" ] && { (exec -a x2p-selftest-orphan sleep 600) & }
if [ -n "${STUB_WAIT_PHOTO-}" ] && [ "${STUB_NO_HOLD-}" != "$nn" ]; then
    i=0; while [ $i -lt 50 ] && ! ls "$logdir"/../photos/"$(printf %02d "$nn")"-*.png > /dev/null 2>&1; do sleep 0.1; i=$((i + 1)); done
else
    sleep 0.3
fi
rc=0
[ "${STUB_RC_SCENE-}" = "$nn" ] && rc=$STUB_RC
echo "board.sh x2 $name rc=$rc verdict=done boot=kexec-dev DEV"
exit $rc
EOF
python3 -I - "$T/stub.png" <<'EOF'
import struct, sys, zlib
def chunk(t, b):
    return struct.pack(">I", len(b)) + t + b + struct.pack(">I", zlib.crc32(t + b) & 0xffffffff)
png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 2, 0, 0, 0)) \
    + chunk(b"IDAT", zlib.compress(b"\0\0\0\0")) + chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(png)
EOF
cat > "$S/shot" <<EOF
#!/bin/bash
echo "shot \$1" >> "\$STUB_LOG"
cp "$T/stub.png" "\$1"
EOF
# stub ssh: the answer of the script's hdmi-check. STUB_HDMI lists the board's
# connectors "NAME STATUS EDID-BYTES" separated by ';' (none: the board has no
# HDMI-A connector at all); STUB_HDMI_RC is the status ssh itself exits with
# (255: the board did not answer at all).
cat > "$S/ssh" <<'EOF'
#!/bin/bash
{ echo "ssh-argv-begin"; printf '%s\n' "$@"; echo "ssh-argv-end"; } >> "$STUB_LOG"
[ -n "${STUB_HDMI-}" ] || STUB_HDMI='card1-HDMI-A-1 connected 256'
# the rows, then the status the script's HDMI_PROBE gives the board: 0 when one
# of them is 'connected' with an edid of some bytes, 1 when there are none, 2
# when the board has no HDMI-A connector at all; STUB_HDMI_RC (255: the board
# did not answer) is the status ssh itself exits with
ok=0 n=0
# STUB_HDMI_RC: ssh itself did not get an answer, so the board said nothing
[ -n "${STUB_HDMI_RC-}" ] && exit "$STUB_HDMI_RC"
if [ "$STUB_HDMI" != none ]; then
    while IFS=' ' read -r name st ed; do
        [ -n "$name" ] || continue
        n=$((n + 1))
        printf '%s\n' "$name $st $ed"
        [ "$st" = connected ] && [ "${ed:-0}" -gt 0 ] && ok=1
    done <<< "$(tr ';' '\n' <<< "$STUB_HDMI")"
    [ "$n" -gt 0 ] || exit 2
    [ "$ok" = 1 ] || exit 1
    exit 0
fi
# no row at all: the board has no HDMI-A connector
exit 2
EOF
chmod +x "$S"/*

# ---- a scratch repository: main, and a commit off it -------------------------------
R=$T/repo
# the host's git configuration (commit.gpgsign, hooks, templates) stays out of it
export GIT_CONFIG_NOSYSTEM=1 GIT_CONFIG_GLOBAL=/dev/null
git init -q -b main "$R"
git -C "$R" config user.email selftest
git -C "$R" config user.name selftest
git -C "$R" config commit.gpgsign false
mkdir -p "$R/driver/samples/zephyr/glmark2"
echo sample > "$R/driver/samples/zephyr/glmark2/CMakeLists.txt"
git -C "$R" add -A && git -C "$R" commit -q -m main
MAIN=$(git -C "$R" rev-parse HEAD)
git -C "$R" checkout -q -b side
echo side >> "$R/driver/samples/zephyr/glmark2/CMakeLists.txt"
git -C "$R" commit -q -am side
SIDE=$(git -C "$R" rev-parse HEAD)
git -C "$R" checkout -q main

mkdir -p "$T/ws/zephyr" "$T/glmark2/src"
touch "$T/glmark2/src/default-benchmarks.h"
export X2P_REPO=$R X2P_MAIN_REF=main X2P_PICTURES=$REAL/tools/cts/glmark2-pictures.txt \
    X2P_WEST=$S/west X2P_MODULES_SH=$S/modules.sh X2P_DEPS_ENV=$S/deps-env.sh X2P_BOARD_SH=$S/board.sh \
    X2P_SSH=$S/ssh X2P_SSH_HOST=x2-stub \
    X2P_POLL=0.1
x2p() { bash "$SCRIPT" "$@"; }

echo "x2-glmark2-pictures selftest"

# ---- 1. list --------------------------------------------------------------------
out=$(x2p list); rc=$?
rc_is "list: exit 0" 0 $rc
is "list: 33 lines" 33 "$(grep -c . <<< "$out")"
labels=$(cut -d' ' -f1 <<< "$out")
is "list: every label is gmNN-<slug>, slug [a-z0-9-] only" 33 "$(grep -cE '^gm[0-9]{2}-[a-z0-9-]+$' <<< "$labels")"
is "list: labels unique" 33 "$(sort -u <<< "$labels" | grep -c .)"
is "list: NN runs 01..33 in order" "$(seq -f 'gm%02g' 1 33 | paste -sd' ')" "$(cut -c1-4 <<< "$labels" | paste -sd' ')"
is "list: the scenes are the host column's, in its order" \
    "$(awk -F' [|] ' '$1 == "host" { print $2 }' "$X2P_PICTURES")" "$(cut -d' ' -f2- <<< "$out")"
check "list: gm13 is the first effect2d kernel" "gm13-effect2d-kernel-0-1-0-1-4-1-0-1-0 [effect2d] kernel=0,1,0;1,-4,1;0,1,0;" "$out"
check "list: gm22 is jellyfish" "gm22-jellyfish-default [jellyfish] <default>" "$out"
# the photo names the record check expects: its slug() and this label's agree
want=$(python3 -I - "$CHECK" <<'EOF'
import importlib.util, sys
spec = importlib.util.spec_from_file_location("rc", sys.argv[1]); m = importlib.util.module_from_spec(spec); spec.loader.exec_module(m)
for i, s in enumerate(m.SCENES, 1): print("gm%02d-%s" % (i, m.slug(s)))
EOF
)
is "list: labels are gmNN-<record check slug()>" "$want" "$labels"

# ---- 2. dry-run build ---------------------------------------------------------------
out=$(ZEPHYR_WS=$T/ws GLMARK2_SRC=$T/glmark2 x2p --dry-run build "$T/img" 2>&1); rc=$?
rc_is "dry-run build: exit 0" 0 $rc
is "dry-run build: 33 west lines" 33 "$(grep -c '^west build ' <<< "$out")"
is "dry-run build: nothing built or created" "no" "$([ -e "$T/img" ] && echo yes || echo no)"
is "dry-run build: west not called" 0 "$(grep -c west-argv-begin "$STUB_LOG")"
check "dry-run build: board and label build dir" "-b armadillo_x2/mimx8ml8/a53 -d $T/img/build-gm01-build-use-vbo-false " "$out"
absent "dry-run build: no build dir named after a scene" "build/[" "$out"
# every printed line, read back by a shell, gives west the intended words
argcheck() { # argcheck NN WANT: line NN's CONFIG_GLMARK2_ARGS word, as a shell reads it
    local line w
    line=$(grep '^west build ' <<< "$out" | sed -n "$1p")
    line=${line%%   #*}
    eval "set -- ${line#west }"
    for w in "$@"; do case $w in -DCONFIG_GLMARK2_ARGS=*) printf '%s' "$w" ;; esac; done
}
is "dry-run build: ':' and '=' (gm01)" '-DCONFIG_GLMARK2_ARGS="-b build:use-vbo=false"' "$(argcheck 1)"
is "dry-run build: ',' and ';' escaped for CMake (gm13)" '-DCONFIG_GLMARK2_ARGS="-b effect2d:kernel=0,1,0\;1,-4,1\;0,1,0\;"' "$(argcheck 13)"
is "dry-run build: gm14 kernel" '-DCONFIG_GLMARK2_ARGS="-b effect2d:kernel=1,1,1,1,1\;1,1,1,1,1\;1,1,1,1,1\;"' "$(argcheck 14)"
is "dry-run build: <default> is the bare scene (gm22)" '-DCONFIG_GLMARK2_ARGS="-b jellyfish"' "$(argcheck 22)"
is "dry-run build: many ':' (gm18)" \
    '-DCONFIG_GLMARK2_ARGS="-b buffer:columns=200:interleave=false:update-dispersion=0.9:update-fraction=0.5:update-method=map"' "$(argcheck 18)"
check "dry-run build: unset GLMARK2_SRC shown as a placeholder" "'-DGLMARK2_SRC=<GLMARK2_SRC>'" "$(x2p --dry-run build "$T/img" 1 2>&1)"
out=$(x2p --dry-run build "$T/img" 3 13 2>&1)
is "dry-run build: a selection builds only those" "2" "$(grep -c '^west build ' <<< "$out")"
check "dry-run build: --commit off HEAD prints the worktree" "worktree add --detach $T/img/tree-${MAIN:0:8} ${MAIN:0:8}" \
    "$(git -C "$R" checkout -q side; x2p --dry-run --commit main build "$T/img" 1 2>&1; git -C "$R" checkout -q main)"

# ---- 3. refusals -----------------------------------------------------------------------
out=$(x2p --dry-run --commit side build "$T/img" 2>&1); rc=$?
rc_is "build: a commit off main is refused (exit 3)" 3 $rc
check "build: the refusal says why" "not an ancestor of main" "$out"
out=$(x2p --dry-run build "$T/a:b" 2>&1); rc=$?
rc_is "build: an out-dir with ':' is refused" 2 $rc
out=$(x2p --dry-run build "$T/img" 34 2>&1); rc=$?
rc_is "build: scene 34 is refused" 2 $rc
out=$(x2p --dry-run build "$T/img" 'texture:texture-filter=mipmap' 2>&1); rc=$?
rc_is "build: a bare glmark2 scene is not a selector" 2 $rc
echo dirty >> "$R/driver/samples/zephyr/glmark2/CMakeLists.txt"
out=$(x2p --dry-run build "$T/img" 2>&1); rc=$?
rc_is "build: HEAD with tracked changes is refused" 3 $rc
git -C "$R" checkout -q -- .

# ---- 4. build with the stub west ------------------------------------------------------
: > "$STUB_LOG"
out=$(ZEPHYR_WS=$T/ws GLMARK2_SRC=$T/glmark2 x2p build "$T/img" 2>&1); rc=$?
rc_is "build: exit 0" 0 $rc
is "build: 33 sha256 lines" 33 "$(grep -cE '^gm[0-9]{2}-[a-z0-9-]+ sha256=[0-9a-f]{64} commit='"${MAIN:0:8}"'$' <<< "$out")"
is "build: only commit, steps.log and the 33 label dirs remain" "35" "$(ls "$T/img" | wc -l)"
is "build: the step log has 33 west steps ok" 33 "$(grep -cE '^[0-9TZ:-]{20} step=build-gm[0-9]{2}-[a-z0-9-]+ ok rc=0 elapsed=[0-9]+$' "$T/img/steps.log")"
is "build: each label dir holds zephyr.bin and zephyr.bin.sha256 only" "zephyr.bin zephyr.bin.sha256" \
    "$(for f in "$T/img"/*/*; do basename "$f"; done | sort -u | paste -sd' ')"
is "build: commit file" "$MAIN" "$(cat "$T/img/commit")"
is "build: sha256 files verify" 33 "$(for d in "$T"/img/gm*/; do (cd "$d" && sha256sum -c --status zephyr.bin.sha256 && echo ok); done | grep -c ok)"
# the words west got for gm13: the escaped kernel reaches .config whole
w13=$(awk '/^west-argv-begin$/ { n++; next } n == 13 && /^-DCONFIG_GLMARK2_ARGS=/' "$STUB_LOG")
is "build: west argv for gm13" '-DCONFIG_GLMARK2_ARGS="-b effect2d:kernel=0,1,0\;1,-4,1\;0,1,0\;"' "$w13"
out=$(ZEPHYR_WS=$T/ws GLMARK2_SRC=$T/glmark2 x2p build "$T/img" 5 2>&1)
check "build: a built image is kept, not rebuilt" "(kept)" "$out"
out=$(ZEPHYR_WS=$T/ws GLMARK2_SRC=$T/glmark2 STUB_NO_MARKER=1 x2p build "$T/img2" 1 2>&1); rc=$?
rc_is "build: an image without the watchdog marker fails (exit 4)" 4 $rc
is "build: nothing kept of it" "no" "$([ -e "$T/img2/gm01-build-use-vbo-false" ] || [ -e "$T/img2/build-gm01-build-use-vbo-false" ] && echo yes || echo no)"
# the .config check catches a ';' CMake would have split: a west that loses the escape
cat > "$S/west-noesc" <<'EOF'
#!/bin/bash
# a west whose CMake drops what follows the first ';', escaped or not
d= args=
for a in "$@"; do case $prev in -d) d=$a ;; esac; case $a in -DCONFIG_GLMARK2_ARGS=*) args=${a#*=} ;; esac; prev=$a; done
v=$(printf '%s' "$args" | sed 's/\\;.*//; s/;.*//'); case $v in *\") ;; *) v="$v\"" ;; esac
mkdir -p "$d/zephyr"; echo "CONFIG_GLMARK2_ARGS=$v" > "$d/zephyr/.config"; echo "gc_wdog_arm: armed" > "$d/zephyr/zephyr.bin"
EOF
chmod +x "$S/west-noesc"
out=$(ZEPHYR_WS=$T/ws GLMARK2_SRC=$T/glmark2 X2P_WEST=$S/west-noesc x2p build "$T/img3" 13 2>&1); rc=$?
rc_is "build: a .config other than the scene fails (exit 4)" 4 $rc
check "build: and says so" ".config has" "$out"
out=$(ZEPHYR_WS=$T/ws GLMARK2_SRC=$T/glmark2 x2p build "$T/img3" 1 2>&1)
git -C "$R" checkout -q side
out=$(ZEPHYR_WS=$T/ws GLMARK2_SRC=$T/glmark2 x2p --commit main build "$T/img4" 1 2>&1); rc=$?
git -C "$R" checkout -q main
rc_is "build: --commit main from a side HEAD builds" 0 $rc
is "build: the worktree is removed afterwards" "no" "$([ -e "$T/img4/tree-${MAIN:0:8}" ] && echo yes || echo no)"
check "build: the worktree's sample was built" "$T/img4/tree-${MAIN:0:8}/driver/samples/zephyr/glmark2" "$(cat "$STUB_LOG")"

# ---- 5. dry-run run ----------------------------------------------------------------
: > "$STUB_LOG"
mkdir -p "$T/rec"
out=$(X2_SHOT_CMD="$S/shot" x2p --dry-run run "$T/img" "$T/rec" 2>&1); rc=$?
rc_is "dry-run run: exit 0" 0 $rc
is "dry-run run: 33 board.sh lines" 33 "$(grep -c '^X2_STOP_CONTAINERS=1 BOARD_BOOT=kexec-dev tools/board.sh --dry-run x2 run ' <<< "$out")"
check "dry-run run: the board.sh line of gm05" "tools/board.sh --dry-run x2 run $T/img/gm05-texture-texture-filter-mipmap/zephyr.bin $T/rec/" "$out"
is "dry-run run: board.sh called 33 times, each with --dry-run" 33 "$(grep -c '^board args=--dry-run x2 run ' "$STUB_LOG")"
is "dry-run run: board.sh env: X2_STOP_CONTAINERS=1 BOARD_BOOT=kexec-dev, no SEL, no NETBOOT_NO_WATCHDOG" 33 \
    "$(grep -c 'STOP=1 BOOT=kexec-dev SEL=unset NNW=unset' "$STUB_LOG")"
is "dry-run run: 33 shot hook calls" 33 "$(grep -c "^on 'board: holding': $S/shot $T/rec/.*-eye-[0-9a-f]\{8\}/photos/[0-9][0-9]-[a-z0-9-]*\.png$" <<< "$out")"
check "dry-run run: shot hook of gm13" "/photos/13-effect2d-kernel-0-1-0-1-4-1-0-1-0.png" "$out"
is "dry-run run: no record created" "" "$(ls "$T/rec")"
is "dry-run run: the hdmi-check is skipped, no ssh" 0 "$(grep -c '^ssh-argv-begin' "$STUB_LOG")"
check "dry-run run: and it says so" "hdmi-check skipped" "$out"
out=$(x2p --dry-run run "$T/img" "$T/rec" 7 2>&1)
check "dry-run run: without X2_SHOT_CMD, shot-now and the wait" "shot-now 07 shading-shading-blinn-phong-inf, then a wait of 15 s" "$out"
echo "$SIDE" > "$T/img4/commit"
out=$(x2p --dry-run run "$T/img4" "$T/rec" 1 2>&1); rc=$?
rc_is "run: images of a commit off main are refused (exit 3)" 3 $rc
cp "$T/img/gm01-build-use-vbo-false/zephyr.bin" "$T/img3/gm01-build-use-vbo-false/zephyr.bin"
printf x >> "$T/img3/gm01-build-use-vbo-false/zephyr.bin"
out=$(x2p --dry-run run "$T/img3" "$T/rec" 1 2>&1); rc=$?
rc_is "run: an image that does not match its sha256 is refused (exit 3)" 3 $rc
out=$(x2p run "$T/img" "$T/rec" 1 2>&1); rc=$?
rc_is "run: without BOARD_UART refused (exit 2)" 2 $rc

# ---- 6. a simulated session: the stub board.sh's console, the shot hook ----------
: > "$STUB_LOG"
out=$(BOARD_UART=stub X2_SHOT_CMD="$S/shot" STUB_WAIT_PHOTO=1 x2p run "$T/img" "$T/rec" 2>&1); rc=$?
rc_is "run: exit 0" 0 $rc
REC=$(ls -d "$T"/rec/*-eye-* 2> /dev/null | head -1)
check "run: the record is <YYYYMMDD-HHMM>-eye-<sha8>" "-eye-" "$(basename "${REC:-none}")"
is "run: board.sh run 33 times, without --dry-run" 33 "$(grep -c '^board args=x2 run .* STOP=1 BOOT=kexec-dev SEL=unset NNW=unset UART=set$' "$STUB_LOG")"
is "run: 33 shots taken on the hold" 33 "$(grep -c '^shot ' "$STUB_LOG")"
is "run: 33 scene lines, all held, shot and pictured" 33 "$(grep -c ' rc=0 holding=yes shot=ok picture=yes$' "$REC/scenes.txt")"
is "run: console.txt holds the 33 picture lines" "$(grep '^glmark2-picture: ' "$FIX/pictures.txt")" "$(cat "$REC/console.txt")"
is "run: meta.txt board, board_measured, commit" "board=x2|board_measured=Armadillo-X2 (i.MX 8M Plus, GC7000UL), stands in for the Verdin iMX8MP|commit=$MAIN" \
    "$(grep -E '^(board|board_measured|commit)=' "$REC/meta.txt" | paste -sd'|')"
is "run: 33 per-label image_sha256 lines" 33 "$(grep -cE '^image_sha256_gm[0-9]{2}-[a-z0-9-]+=[0-9a-f]{64}$' "$REC/meta.txt")"
agg=$(sha256sum < "$REC/images.sha256" | cut -d' ' -f1)
is "run: image_sha256 is the manifest's, the last line" "image_sha256=$agg" "$(tail -1 "$REC/meta.txt")"
is "run: the name's sha8 is the manifest's" "${agg:0:8}" "${REC: -8}"
absent "run: no scratch path in the kept board.sh output" "$T" "$(cat "$REC"/runs/*.out)"
out=$(python3 -I "$CHECK" "$REC" 2>&1); rc=$?
rc_is "record check: complete (exit 0)" 0 $rc
# the normal run's step log: every step that started ended ok, nothing failed
SL=$(cat "$REC/steps.log")
is "run: no step failed" 0 "$(grep -c ' fail rc=' <<< "$SL")"
is "run: every started step ended ok" \
    "$(grep -oE 'step=[a-z0-9-]+ start' <<< "$SL" | sed 's/ start$//' | sort)" \
    "$(grep -oE 'step=[a-z0-9-]+ ok' <<< "$SL" | sed 's/ ok$//' | sort)"
is "run: 33 board steps and 33 shot steps ok" 66 "$(grep -cE 'step=(board-gm[0-9]{2}-[a-z0-9-]+|shot-[0-9]{2}) ok rc=0 elapsed=[0-9]+' <<< "$SL")"
has "run: the run's last line is its ok" 'step=run ok rc=0 elapsed=[0-9]+' "$(tail -1 <<< "$SL")"
check "record check: verdict" "complete (0 problems)" "$out"

# a resumed session: one scene again into the same record, its line replaced
out=$(BOARD_UART=stub X2_SHOT_CMD="$S/shot" STUB_WAIT_PHOTO=1 STUB_STAMP=20000101-0000 x2p run "$T/img" "$REC" 5 2>&1); rc=$?
rc_is "run: resuming the record for scene 5" 0 $rc
is "run: still 33 picture lines" 33 "$(grep -c '^glmark2-picture: ' "$REC/console.txt")"
is "run: scene 5's line once" 1 "$(grep -c 'texture-filter=mipmap: ' "$REC/console.txt")"
out=$(x2p --dry-run run "$T/img3" "$REC" 1 2>&1); rc=$?
rc_is "run: a record of other images is refused (exit 3)" 3 $rc

# no shot command: shot-now lines, photographs missing; a scene without the
# hold and a scene without a picture line
rm -rf "$T/rec2"; mkdir -p "$T/rec2"
out=$(BOARD_UART=stub X2_SHOT_WAIT=0 STUB_NO_HOLD=3 STUB_NO_PICTURE=4 x2p run "$T/img" "$T/rec2" 2>&1); rc=$?
rc_is "run without shots: a scene without a picture line is exit 4" 4 $rc
is "run without shots: 32 shot-now lines (not for the scene without the hold)" 32 "$(grep -c '^shot-now [0-9][0-9] [a-z0-9-]*$' <<< "$out")"
check "run without shots: shot-now of gm13" "shot-now 13 effect2d-kernel-0-1-0-1-4-1-0-1-0" "$out"
REC2=$(ls -d "$T"/rec2/*-eye-* | head -1)
check "run without shots: scene 3 not held" "03 gm03-texture-texture-filter-nearest rc=0 holding=no shot=none picture=yes" "$(cat "$REC2/scenes.txt")"
check "run without shots: scene 4 no picture" "04 gm04-texture-texture-filter-linear rc=0 holding=yes shot=missing picture=no" "$(cat "$REC2/scenes.txt")"
out=$(python3 -I "$CHECK" "$REC2" 2>&1); rc=$?
rc_is "record check without shots: incomplete" 1 $rc
is "record check without shots: 33 photograph problems and scene 4's console line, nothing else" \
    "34" "$(grep -c . <<< "$out" | awk '{ print $1 - 1 }')"
is "record check without shots: the problems are photographs and the one console line" 34 \
    "$(grep -cE '^(photograph: missing [0-9]{2}-|console: no glmark2-picture line for scene 04 )' <<< "$out")"

# a board that does not come back stops the session
rm -rf "$T/rec3"; mkdir -p "$T/rec3"
out=$(BOARD_UART=stub X2_SHOT_WAIT=0 STUB_RC_SCENE=2 STUB_RC=5 x2p run "$T/img" "$T/rec3" 2>&1); rc=$?
rc_is "run: board.sh rc 5 stops the session (exit 5)" 5 $rc
is "run: no scene after it" 2 "$(grep -c . "$(ls -d "$T"/rec3/*-eye-*)/scenes.txt")"

# ---- 7. the hdmi-check: the connector the record's pictures come from ----------------
# The X2's HDMI output was not connected (an empty edid with it) while three
# sessions waited for a KVM screenshot that could not come. The check runs once,
# before the first scene, and stops the run when no connector can show a picture.
leftovers() { ps -eo args= | grep -cE '^x2p-selftest-(hang|orphan|ssh|shot|west)' ; }
steplines() { cat "$(ls -d "$1"/*-eye-* | head -1)/steps.log"; }
STEPRE='^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z step=[a-z0-9-]+ (start rc=-|ok rc=0|fail rc=[0-9]+) elapsed=[0-9]+( .*)?$'
hdmi_run() { # hdmi_run DIR NAME=VALUE...: one scene, with the stub's answer set
    local dir=$1
    shift
    rm -rf "$T/$dir"; mkdir -p "$T/$dir"; : > "$STUB_LOG"
    (
        export BOARD_UART=stub X2_SHOT_CMD="$S/shot" STUB_WAIT_PHOTO=1 "$@"
        x2p run "$T/img" "$T/$dir" 1 2>&1
    )
}

# a connector that is connected with an edid: the session goes on
out=$(hdmi_run recH 'STUB_HDMI=card0-HDMI-A-1 connected 256'); rc=$?
rc_is "hdmi-check: a connected connector with an edid runs the scene" 0 $rc
RECH=$(ls -d "$T"/recH/*-eye-* | head -1)
check "hdmi-check: the step is logged" "step=hdmi-check ok rc=0" "$(steplines "$T/recH")"
is "hdmi-check: it is the first step of the run" "step=hdmi-check start" \
    "$(grep -oE 'step=[a-z0-9-]+ (ok|start)' "$RECH/steps.log" | head -1)"
is "hdmi-check: one ssh" 1 "$(grep -c '^ssh-argv-begin' "$STUB_LOG")"
is "hdmi-check: to the host the run names" 1 "$(grep -cx 'x2-stub' "$STUB_LOG")"
# the connector is found by glob, and both of its files are read: a fixed card
# number, or a check that reads no edid, would let the stall through
check "hdmi-check: the probe globs every HDMI-A connector" "/sys/class/drm/card*-HDMI-A-*" "$(cat "$STUB_LOG")"
check "hdmi-check: and reads the connector's status" '$c/status' "$(cat "$STUB_LOG")"
check "hdmi-check: and the size of its edid" 'wc -c < "$c/edid"' "$(cat "$STUB_LOG")"
is "hdmi-check: the scene ran" "01 gm01-build-use-vbo-false rc=0 holding=yes shot=ok picture=yes" "$(cat "$RECH/scenes.txt")"
is "hdmi-check: the check itself passed, no step failed" 0 "$(steplines "$T/recH" | grep -c 'step=hdmi-check fail')"

# not connected: the run stops before the first scene, and says who must act
out=$(hdmi_run recH1 'STUB_HDMI=card1-HDMI-A-1 disconnected 0'); rc=$?
rc_is "hdmi-check: a connector that is not connected stops the run (exit 2)" 2 $rc
check "hdmi-check: it stopped at the connector" "card1-HDMI-A-1 disconnected, edid 0 B" "$out"
check "hdmi-check: and says a person has to reconnect the KVM" "a person has to reconnect the KVM" "$out"
check "hdmi-check: the step log names it" "step=hdmi-check fail rc=1" "$(steplines "$T/recH1")"
check "hdmi-check: and the run" "step=run fail" "$(steplines "$T/recH1")"
is "hdmi-check: no scene step was started" 0 "$(steplines "$T/recH1" | grep -cE 'step=(board|shot|drain)-')"
is "hdmi-check: board.sh was not called" 0 "$(grep -c '^board args=' "$STUB_LOG")"
is "hdmi-check: no screenshot was taken" 0 "$(grep -c '^shot ' "$STUB_LOG")"
is "hdmi-check: no scene line" "no" "$([ -e "$(ls -d "$T"/recH1/*-eye-*)/scenes.txt" ] && echo yes || echo no)"
is "hdmi-check: every step-log line is '<UTC time> step=<name> <state> rc=<n> elapsed=<s>'" 0 \
    "$(steplines "$T/recH1" | grep -cvE "$STEPRE")"

# connected, but no edid: the same
out=$(hdmi_run recH2 'STUB_HDMI=card2-HDMI-A-1 connected 0'); rc=$?
rc_is "hdmi-check: an empty edid stops the run (exit 2)" 2 $rc
check "hdmi-check: it names the connector and its edid" "card2-HDMI-A-1 connected, edid 0 B" "$out"
is "hdmi-check: no scene step" 0 "$(steplines "$T/recH2" | grep -cE 'step=(board|shot|drain)-')"

# no HDMI-A connector at all, and a board that does not answer
out=$(hdmi_run recH3 'STUB_HDMI=none'); rc=$?
rc_is "hdmi-check: a board with no HDMI-A connector stops the run (exit 2)" 2 $rc
check "hdmi-check: and says so" "the board has no /sys/class/drm/card*-HDMI-A-* connector" "$out"
out=$(hdmi_run recH4 'STUB_HDMI=none' 'STUB_HDMI_RC=255'); rc=$?
rc_is "hdmi-check: a board that does not answer stops the run (exit 2)" 2 $rc
check "hdmi-check: and says so" "the board did not answer the hdmi-check (rc 255)" "$out"

# a second connector: one that is connected is enough
out=$(hdmi_run recH5 'STUB_HDMI=card0-HDMI-A-1 disconnected 0;card1-HDMI-A-1 connected 256'); rc=$?
rc_is "hdmi-check: one connected connector of several lets the run go on" 0 $rc

# the check is bounded like every other step
printf '#!/bin/bash\nexec -a x2p-selftest-ssh sleep 600\n' > "$S/ssh-hang"
chmod +x "$S/ssh-hang"
rm -rf "$T/recH6"; mkdir -p "$T/recH6"
out=$(X2P_SSH=$S/ssh-hang BOARD_UART=stub X2P_T_HDMI=2 x2p run "$T/img" "$T/recH6" 1 2>&1); rc=$?
rc_is "hdmi-check: an ssh that never returns ends the run with exit 6" 6 $rc
has "hdmi-check: the step log names its timeout" 'step=hdmi-check fail rc=124 elapsed=[0-9]+ timeout after 2 s$' "$(steplines "$T/recH6")"
check "hdmi-check: the message names the step" "step hdmi-check timed out" "$out"
is "hdmi-check: no scene step" 0 "$(steplines "$T/recH6" | grep -cE 'step=(board|shot|drain)-')"
sleep 1
is "hdmi-check: nothing left" 0 "$(leftovers)"

# ---- 8. the bounds: every blocking step times out, is named, and leaves nothing --

# the real board.sh with an ssh that never returns: its first board call blocks
FK=$T/fake
mkdir -p "$FK/bin" "$FK/tools" "$FK/img/gm01-build-use-vbo-false" "$FK/rec"
printf '#!/bin/bash\nexec -a x2p-selftest-ssh sleep 600\n' > "$FK/bin/ssh"
cp "$FK/bin/ssh" "$FK/bin/scp"
printf '#!/bin/bash\nexit 1\n' > "$FK/bin/ping"
printf '#!/bin/sh\nexit 0\n' > "$FK/tools/kexec_zephyr"
cp "$FK/tools/kexec_zephyr" "$FK/tools/snvs_lpgpr"
chmod +x "$FK/bin/"* "$FK/tools/"*
# an image board.sh's own checks accept: an AArch64 Image header, its size, the marker
python3 -I -c 'import struct, sys
h = bytearray(64); h[16:24] = struct.pack("<Q", 4096); h[56:60] = b"ARM\x64"
open(sys.argv[1], "wb").write(bytes(h) + b"image gc_wdog_arm: armed\n")' "$FK/img/gm01-build-use-vbo-false/zephyr.bin"
(cd "$FK/img/gm01-build-use-vbo-false" && sha256sum zephyr.bin > zephyr.bin.sha256)
echo "$MAIN" > "$FK/img/commit"
t0=$(date +%s)
out=$(PATH="$FK/bin:$PATH" X2P_BOARD_SH="$REAL/tools/board.sh" BOARD_HOST=root@board.invalid BOARD_UART=localhost:9 \
    X2_CONSOLE_WAIT=0 X2_TOOLS="$FK/tools" BOARD_LOCK="$FK/lock" X2P_T_SCENE=6 x2p run "$FK/img" "$FK/rec" 1 2>&1); rc=$?
dt=$(($(date +%s) - t0))
rc_is "hanging ssh: the run ends with exit 6" 6 $rc
if [ "$dt" -le 40 ]; then ok "hanging ssh: ended in ${dt} s (bound 6 s + 20 s KILL grace)"; else bad "hanging ssh: took ${dt} s"; fi
has "hanging ssh: the step log names the step" 'step=board-gm01-build-use-vbo-false fail rc=124 elapsed=[0-9]+ timeout after 6 s$' "$(steplines "$FK/rec")"
has "hanging ssh: and the run" 'step=run fail rc=124 elapsed=[0-9]+ timeout at step board-gm01-build-use-vbo-false$' "$(steplines "$FK/rec")"
check "hanging ssh: the message names the step" "step board-gm01-build-use-vbo-false timed out" "$out"
is "hanging ssh: every step-log line is '<UTC time> step=<name> <state> rc=<n> elapsed=<s>'" 0 "$(steplines "$FK/rec" | grep -cvE "$STEPRE")"
has "hanging ssh: printed too" 'step=board-gm01-build-use-vbo-false start rc=- elapsed=0 \(<= 6 s\)' "$out"
sleep 1
is "hanging ssh: no stub ssh left (board.sh's nested timeouts went with its session)" 0 "$(leftovers)"

# a board.sh that never ends
rm -rf "$T/rec4"; mkdir -p "$T/rec4"
t0=$(date +%s)
out=$(BOARD_UART=stub X2_SHOT_WAIT=0 STUB_HANG=2 X2P_T_SCENE=3 x2p run "$T/img" "$T/rec4" 1 2 3 2>&1); rc=$?
dt=$(($(date +%s) - t0))
rc_is "hanging board.sh: exit 6" 6 $rc
if [ "$dt" -le 30 ]; then ok "hanging board.sh: ended in ${dt} s"; else bad "hanging board.sh: took ${dt} s"; fi
has "hanging board.sh: step timeout" 'step=board-gm02-build-use-vbo-true fail rc=124 elapsed=[0-9]+ timeout after 3 s$' "$(steplines "$T/rec4")"
is "hanging board.sh: scene 1 done, scene 2 timed out, no scene 3" "rc=0 rc=timeout" \
    "$(grep -o 'rc=[a-z0-9]*' "$(ls -d "$T"/rec4/*-eye-*)/scenes.txt" | paste -sd' ')"
sleep 1
is "hanging board.sh: nothing left" 0 "$(leftovers)"

# a board.sh that ends but leaves a child holding its output (the old script's
# wait for tee never returned)
rm -rf "$T/rec5"; mkdir -p "$T/rec5"
t0=$(date +%s)
out=$(BOARD_UART=stub X2_SHOT_WAIT=0 STUB_ORPHAN=1 x2p run "$T/img" "$T/rec5" 1 2>&1); rc=$?
dt=$(($(date +%s) - t0))
rc_is "orphaned child: the run still ends (exit 0)" 0 $rc
if [ "$dt" -le 20 ]; then ok "orphaned child: ended in ${dt} s"; else bad "orphaned child: took ${dt} s"; fi
has "orphaned child: the drain step says so" "step=drain-gm01-build-use-vbo-false ok rc=0 elapsed=[0-9]+ \(1 process\(es\) of board.sh's session were left" "$(steplines "$T/rec5")"
sleep 1
is "orphaned child: nothing left" 0 "$(leftovers)"

# a screenshot command that never returns stops the session after its scene
printf '#!/bin/bash\nexec -a x2p-selftest-shot sleep 600\n' > "$S/shot-hang"
chmod +x "$S/shot-hang"
rm -rf "$T/rec6"; mkdir -p "$T/rec6"
out=$(BOARD_UART=stub X2_SHOT_CMD="$S/shot-hang" X2P_T_SHOT=2 x2p run "$T/img" "$T/rec6" 1 2 2>&1); rc=$?
rc_is "hanging shot command: exit 6" 6 $rc
has "hanging shot command: step shot-01 timeout" 'step=shot-01 fail rc=124 elapsed=[0-9]+ timeout after 2 s$' "$(steplines "$T/rec6")"
check "hanging shot command: scene line" "01 gm01-build-use-vbo-false rc=0 holding=yes shot=timeout" "$(cat "$(ls -d "$T"/rec6/*-eye-*)/scenes.txt")"
is "hanging shot command: no second scene" 1 "$(grep -c . "$(ls -d "$T"/rec6/*-eye-*)/scenes.txt")"
sleep 1
is "hanging shot command: nothing left" 0 "$(leftovers)"

# the wall cuts a step's bound to the wall's time left: a wall one second
# under the scene's own bound, which no setup of this run comes near, so the
# scene starts with the wall running; its bound is what the wall had left
# when it started, at least the wall less the whole run's time
rm -rf "$T/rec8"; mkdir -p "$T/rec8"
t0=$(date +%s)
out=$(BOARD_UART=stub X2_SHOT_WAIT=0 X2P_T_SCENE=2100 X2P_WALL_S=2099 x2p run "$T/img" "$T/rec8" 1 2>&1); rc=$?
dt=$(($(date +%s) - t0))
rc_is "wall cut: the run ends (exit 0)" 0 $rc
b=$(sed -nE 's/.* step=board-gm01-build-use-vbo-false start rc=- elapsed=0 \(<= ([0-9]+) s\)$/\1/p' "$(ls -d "$T"/rec8/*-eye-* | head -1)/steps.log")
if [ -n "$b" ] && [ "$b" -le 2099 ] && [ "$b" -ge $((2099 - dt)) ]; then
    ok "wall cut: the scene's step is cut to the wall's time left (<= $b s, run ${dt} s)"
else
    bad "wall cut: the scene's step bound '$b', wanted 2099 - ${dt}..2099 s: $(steplines "$T/rec8")"
fi

# the wall running out ends the run, exit 7, at the step it stopped: the
# hanging scene, cut to the wall's time left, or, when the run's setup took the
# whole wall, an earlier step not started; the step log names that step and
# the step's own line says the wall stopped it
rm -rf "$T/rec7"; mkdir -p "$T/rec7"
t0=$(date +%s)
out=$(BOARD_UART=stub X2_SHOT_WAIT=0 STUB_HANG=1 X2P_WALL_S=3 x2p run "$T/img" "$T/rec7" 1 2>&1); rc=$?
dt=$(($(date +%s) - t0))
rc_is "wall limit: exit 7" 7 $rc
if [ "$dt" -le 30 ]; then ok "wall limit: ended in ${dt} s"; else bad "wall limit: took ${dt} s"; fi
sl=$(steplines "$T/rec7")
has "wall limit: step wall timeout" 'step=wall fail rc=124 elapsed=[0-9]+ timeout after 3 s \(X2P_WALL_S\), at step [a-z0-9-]+$' "$sl"
ws=$(sed -nE 's/.* step=wall fail rc=124 elapsed=[0-9]+ timeout after 3 s \(X2P_WALL_S\), at step ([a-z0-9-]+)$/\1/p' <<< "$sl")
has "wall limit: the step it names ($ws) timed out at the wall, or was not started" \
    "step=${ws:-none} fail rc=124 elapsed=[0-9]+ timeout (after [0-9]+ s|not started: the wall limit of 3 s \\(X2P_WALL_S\\) ran out)$" "$sl"
out=$(x2p --wall-minutes 0 list 2>&1); rc=$?
rc_is "--wall-minutes 0 is refused (exit 2)" 2 $rc
out=$(X2_RUN_WALL=0 x2p list 2>&1); rc=$?
rc_is "X2_RUN_WALL=0 is refused (exit 2)" 2 $rc
out=$(x2p --wall-minutes x list 2>&1); rc=$?
rc_is "--wall-minutes x is refused (exit 2)" 2 $rc
out=$(X2P_T_SCENE=-1 x2p list 2>&1); rc=$?
rc_is "a step bound that is not whole seconds is refused (exit 2)" 2 $rc

# a west that never returns
printf '#!/bin/bash\nexec -a x2p-selftest-west sleep 600\n' > "$S/west-hang"
chmod +x "$S/west-hang"
out=$(ZEPHYR_WS=$T/ws GLMARK2_SRC=$T/glmark2 X2P_WEST=$S/west-hang X2P_T_BUILD=2 x2p build "$T/img5" 1 2 2>&1); rc=$?
rc_is "hanging west: exit 6" 6 $rc
has "hanging west: step build timeout" 'step=build-gm01-build-use-vbo-false fail rc=124 elapsed=[0-9]+ timeout after 2 s$' "$(cat "$T/img5/steps.log")"
check "hanging west: the message names the step" "step build-gm01-build-use-vbo-false timed out" "$out"
absent "hanging west: no second build" "build-gm02" "$(cat "$T/img5/steps.log")"
sleep 1
is "hanging west: nothing left" 0 "$(leftovers)"

# ---- 9. the script itself -----------------------------------------------------------
bash -n "$SCRIPT" && ok "bash -n" || bad "bash -n"
if command -v shellcheck > /dev/null; then
    shellcheck -S warning "$SCRIPT" > "$T/sc.txt" 2>&1 && ok "shellcheck -S warning" || bad "shellcheck: $(head -5 "$T/sc.txt")"
fi
absent "the script names no address" "192.168." "$(cat "$SCRIPT")"

if [ "$fail" = 0 ]; then echo "x2-glmark2-pictures selftest: all passed"; exit 0; fi
echo "x2-glmark2-pictures selftest: $fail failed"
exit 1
