#!/usr/bin/env bash
# board-stage-dryrun-selftest.sh: board-stage.sh's dry run says what a real run
# does. No board, no image, no deps layout: board-stage.sh is copied into a
# scratch repository whose tools are stubs that log their words and their
# environment (am62p-deqp-images.sh, board.sh, deps-env.sh, ssh).
#   bash tools/cts/board-stage-dryrun-selftest.sh
# Checks (the three defects of the dry run, D1-D3):
#   D1  a dry run of any am62p set (deqp, ms4 too) runs nothing: no ssh, no
#       build, no board.sh, no layout read
#   D2  the dry run's board.sh line carries TREE_ROWS, RUN_BOUND, RETURN_BOUND
#       and BOARD_MUSTPASS, and a real run's board.sh gets the same values
#       (the gles3 mustpass, not board.sh's GLES2 default)
#   D3  the image listing is made with DEQP_MODULE=gles3 (per-image mustpass
#       counts), and the -n3d1 suffix is the same in the build and record
#       directories of the dry run and of a real run, labels img<N>-<sha8>
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
SRC=$HERE/board-stage.sh
T=$(mktemp -d "${TMPDIR:-/tmp}/bsdry.XXXXXX")
trap 'rm -rf "$T"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
check() { # check DESC CMD...: CMD succeeds
    local d=$1; shift
    if "$@" > /dev/null 2>&1; then ok "$d"; else bad "$d"; fi
}

R=$T/repo
mkdir -p "$R/tools/cts" "$R/driver/src/fw" "$T/deqp-gles3/build/modules/gles3" "$T/stubbin"
cp "$SRC" "$R/tools/cts/board-stage.sh"
printf 'import sys\nsys.exit(0)\n' > "$R/tools/cts/board-stage-lossy.py"   # the lossy check is not under test
: > "$T/deqp-gles3/build/modules/gles3/libdeqp-gles3-package.a"
: > "$R/driver/src/fw/pvr_fw_blob.h"
printf '# image-less table\nA.*\nB.*\n' > "$R/tools/cts/am62p-gles3-tree.txt"
LOG=$T/calls.log
: > "$LOG"
# stubs: log "<name> <args>" and the variables the stage must pass
stub() { printf '#!/usr/bin/env bash\n%s\n' "$2" > "$1"; chmod +x "$1"; }
VARS='for v in DEQP_MODULE DEQP_WORK DEQP_PVR_NATIVE_3D TREE_ROWS RUN_BOUND RETURN_BOUND BOARD_MUSTPASS TREE_IMAGE_DIR TREE_TAG; do [ -n "${!v+x}" ] && printf " %s=%s" "$v" "${!v}"; done; echo'
stub "$R/tools/cts/am62p-deqp-images.sh" "echo \"images \$* |\$($VARS)\" >> '$LOG'; [ \"\$1\" = --dry-run ] && echo \"1 img1-\${4:-x} A.* [mustpass: 3 cases]\"; exit 0"
stub "$R/tools/board.sh" "echo \"board \$* |\$($VARS)\" >> '$LOG'; exit 0"
stub "$R/tools/cts/deps-env.sh" "echo \"layout-read \$*\" >> '$LOG'; [ \"\$1\" = --check ] && exit 0; echo \"ZEPHYR_WS=$T DEQP_WORK=$T/deqp PVR_FW_BLOB=$T\""
stub "$R/tools/cts/zephyr-modules.sh" "echo mods"
for c in ssh sudo west scp rsync; do stub "$T/stubbin/$c" "echo \"$c \$*\" >> '$LOG'"; done
(cd "$R" && git init -q . && git add -A && git -c user.name=t -c user.email=t@t commit -qm init) || { echo "scratch repo failed"; exit 2; }
H8=$(git -C "$R" rev-parse --short=8 HEAD)

stage() { # stage ENV... -- ARGS: run the copied board-stage.sh in the scratch repo
    local envs=()
    while [ "$1" != -- ]; do envs+=("$1"); shift; done; shift
    (cd "$R" && env PATH="$T/stubbin:$PATH" GLES3_WORK="$T/deqp-gles3" BOARD_HOST=u@h BOARD_UART=h:1 \
        "${envs[@]}" bash tools/cts/board-stage.sh "$@") 2>&1
}
BOUNDS=(TREE_ROWS=0-1 RUN_BOUND=900 RETURN_BOUND=240 DEQP_PVR_NATIVE_3D=1)

# D1: dry runs of every am62p set execute nothing
for set in gles3 deqp ms4 common; do
    : > "$LOG"
    out=$(stage BOARD_STAGE_DRY_RUN=1 "${BOUNDS[@]}" -- am62p $set); rc=$?
    check "D1 dry run am62p $set exits 0" test "$rc" = 0
    check "D1 dry run am62p $set runs no ssh/west/board.sh/layout (calls: $(grep -v '^images --dry-run' "$LOG" | wc -l))" \
        test "$(grep -vc '^images --dry-run' "$LOG")" = 0
done

# D2/D3: the dry run's words
: > "$LOG"
dry=$(stage BOARD_STAGE_DRY_RUN=1 "${BOUNDS[@]}" -- am62p gles3)
bline=$(grep 'tools/board.sh am62p tree' <<< "$dry")
for w in TREE_ROWS=0-1 RUN_BOUND=900 RETURN_BOUND=240 BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt \
    TREE_IMAGE_DIR=build/deqp/am62p-gles3-$H8-n3d1 "TREE_TAG=$H8"; do
    check "D2 dry board.sh line has $w" grep -qF -- "$w" <<< "$bline"
done
check "D2 dry run names the bounds" grep -q 'run bound: 900  return bound: 240' <<< "$dry"
check "D3 dry image listing ran with DEQP_MODULE=gles3" grep -q '^images --dry-run .*DEQP_MODULE=gles3' "$LOG"
check "D3 dry image listing shows mustpass counts" grep -q '\[mustpass: 3 cases\]' <<< "$dry"
check "D3 dry image labels are img<N>-$H8" grep -q "^  1 img1-$H8 " <<< "$dry"
check "D3 dry build dir has the -n3d1 suffix" grep -q "am62p-gles3-$H8-n3d1 $H8" <<< "$dry"
check "D3 dry record dir has the -n3d1 suffix" grep -q "records/am62p/deqp-gles3-$H8-n3d1\$" <<< "$bline"

# a real run (stubs), same environment: same words
: > "$LOG"
real=$(stage "${BOUNDS[@]}" -- am62p gles3); rc=$?
check "real run (stubs) exits 0" test "$rc" = 0
rb=$(grep '^board ' "$LOG")
for w in TREE_ROWS=0-1 RUN_BOUND=900 RETURN_BOUND=240 BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt \
    TREE_IMAGE_DIR=build/deqp/am62p-gles3-$H8-n3d1 "TREE_TAG=$H8"; do
    check "D2 real board.sh got $w" grep -qF -- "$w" <<< "$rb"
done
check "D2 real board.sh args match the dry line" grep -qF "tools/board.sh am62p tree tools/cts/am62p-gles3-tree.txt records/am62p/deqp-gles3-$H8-n3d1" <<< "$real"
check "D3 real image build ran with DEQP_MODULE=gles3 and the arm" \
    grep -q "^images tools/cts/am62p-gles3-tree.txt build/deqp/am62p-gles3-$H8-n3d1 $H8 .*DEQP_MODULE=gles3.*DEQP_PVR_NATIVE_3D=1" "$LOG"
check "real run's printed line names the bounds" grep -q "^board-stage.sh\\\$ env TREE_IMAGE_DIR=.*RUN_BOUND=900 RETURN_BOUND=240" <<< "$real"
check "stage-notes records the bounds" grep -q 'RUN_BOUND=900 RETURN_BOUND=240' "$R/records/am62p/deqp-gles3-$H8-n3d1/stage-notes.txt"
# a caller's own BOARD_MUSTPASS wins
: > "$LOG"
dry=$(stage BOARD_STAGE_DRY_RUN=1 BOARD_MUSTPASS=x/mp.txt -- am62p gles3)
check "D2 a given BOARD_MUSTPASS is kept" grep -q 'BOARD_MUSTPASS=x/mp.txt tools/board.sh' <<< "$dry"

[ "$fail" = 0 ] && echo "board-stage-dryrun-selftest: all ok" || echo "board-stage-dryrun-selftest: FAILED"
exit "$fail"
