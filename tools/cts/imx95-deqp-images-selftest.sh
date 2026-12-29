#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Selftest of `imx95-deqp-images.sh --dry-run` over mali-gles2-tree.txt: needs
# neither the Zephyr nor the dEQP tree, builds nothing.
#   (a) the dry run names the table's labels, once each, in table order
#   (b) the wrapper passes the board verdin_imx95/mimx9596/a55 (a stub
#       builder records its arguments)
#   (c) a LABEL argument selects only that row
#   (d) a malformed table is refused with a non-zero exit; an unknown label is
#       refused only if the scripts document it (they do not: SKIP)
#   (e) the build, from a scratch copy of the scripts against a fake west
#       (run by a fake python), cmake and ninja (#25311): every image failing,
#       one image failing (stop, and --keep-going) and a python without
#       jsonschema each give a non-zero exit and name what is missing; a
#       good build gives 0 and hands cmake west's interpreter as WEST_PYTHON
# Usage: sh tools/cts/imx95-deqp-images-selftest.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
tmp=$(mktemp -d "${TMPDIR:-/tmp}/imx95-images-selftest.XXXXXX") || exit 2
trap 'rm -rf "$tmp"' EXIT
table=$here/testdata/imx95-deqp-images/tree.txt
pass=0
fail=0
ok() { pass=$((pass + 1)); echo "ok   $1"; }
bad() { fail=$((fail + 1)); echo "FAIL $1"; }
check() { if [ "$1" = 0 ]; then ok "$2"; else bad "$2"; fi; }
labels() { awk '{ print $1 }'; }

want=$(awk '/^# image [A-Za-z0-9]+:/ { l = $3; sub(/:$/, "", l); print l }' "$table")
n=$(echo "$want" | wc -l)
[ "$n" -eq 5 ]
check $? "the fixture table has 5 image labels (found $n)"

# (a)
out=$(bash "$here/imx95-deqp-images.sh" --dry-run "$table" "$tmp/img" 2>&1)
check $? "(a) dry run exits 0"
got=$(echo "$out" | labels)
[ "$got" = "$want" ]
check $? "(a) dry run names the $n labels once each, in table order"
[ ! -e "$tmp/img" ]
check $? "(a) dry run builds nothing"

# (b) the wrapper copied next to a stub builder that records its arguments
mkdir "$tmp/stub"
cp "$here/imx95-deqp-images.sh" "$tmp/stub/"
printf '#!/bin/sh\necho "$@" > "%s/args"\n' "$tmp" > "$tmp/stub/deqp-tree-images.sh"
chmod +x "$tmp/stub/deqp-tree-images.sh"
bash "$tmp/stub/imx95-deqp-images.sh" --dry-run "$table" "$tmp/img" > /dev/null 2>&1
[ "$(cat "$tmp/args" 2>/dev/null)" = "verdin_imx95/mimx9596/a55 --dry-run $table $tmp/img" ]
check $? "(b) board verdin_imx95/mimx9596/a55 is the builder's first argument"

# (c)
l1=$(echo "$want" | sed -n 1p)
l2=$(echo "$want" | sed -n 3p)
out=$(bash "$here/imx95-deqp-images.sh" --dry-run "$table" "$tmp/img" "$l2" 2>&1)
[ "$(echo "$out" | labels)" = "$l2" ]
check $? "(c) one LABEL ($l2) selects only that row"
out=$(bash "$here/imx95-deqp-images.sh" --dry-run "$table" "$tmp/img" "$l2" "$l1" 2>&1)
[ "$(echo "$out" | labels)" = "$(printf '%s\n%s' "$l1" "$l2")" ]
check $? "(c) two LABELs select those two rows, in table order"

# (d)
printf '# image A1: x\nCONFIG_DEQP_CASE=ok\nstray filter\n' > "$tmp/bad.txt"
bash "$here/imx95-deqp-images.sh" --dry-run "$tmp/bad.txt" "$tmp/img" > /dev/null 2>&1
rc=$?
[ "$rc" -ne 0 ]
check $? "(d) a filter line without a label is refused (rc=$rc)"
bash "$here/imx95-deqp-images.sh" --dry-run "$tmp/none.txt" "$tmp/img" > /dev/null 2>&1
rc=$?
[ "$rc" -ne 0 ]
check $? "(d) a missing table is refused (rc=$rc)"
echo "SKIP (d) unknown label refused: the headers do not document it (a dry run with one prints nothing and exits 0)"

# (f) the old walks' switch: the T6's conf fragment, opt-in (the shader NIR
# path is the default image)
out=$(MALI_SHADER_NIR=0 bash "$here/imx95-deqp-images.sh" --dry-run "$table" "$tmp/img" 2>&1)
rc=$?
[ "$rc" = 0 ] && [ "$(echo "$out" | grep -c '\[-DEXTRA_CONF_FILE=old-walks.conf\]$')" = "$n" ] && [ ! -e "$tmp/img" ]
check $? "(f) MALI_SHADER_NIR=0 --dry-run: every row carries old-walks.conf, nothing built (rc=$rc)"
out=$(env -u MALI_SHADER_NIR bash "$here/imx95-deqp-images.sh" --dry-run "$table" "$tmp/img" 2>&1)
case $out in *old-walks*) false ;; *) true ;; esac
check $? "(f) without the switch no row names old-walks.conf"
out1=$(MALI_SHADER_NIR=1 bash "$here/imx95-deqp-images.sh" --dry-run "$table" "$tmp/img" 2>&1)
[ "$out1" = "$out" ]
check $? "(f) MALI_SHADER_NIR=1 is the default image: the same dry run as without the switch"
MALI_SHADER_NIR=2 bash "$here/imx95-deqp-images.sh" --dry-run "$table" "$tmp/img" > /dev/null 2>&1
[ $? -ne 0 ]
check $? "(f) MALI_SHADER_NIR=2 is refused"

# the check must notice a lost label
grep -v "^# image $l1:" "$table" > "$tmp/short.txt"
out=$(bash "$here/imx95-deqp-images.sh" --dry-run "$tmp/short.txt" "$tmp/img" 2>&1)
[ "$(echo "$out" | labels)" != "$want" ]
check $? "(a) a table without $l1 gives a different label list"

# (e) the build. A scratch copy of the repository layout (the Mali firmware
# header must exist there, never in this checkout), a stage 1 with its
# package, a west workspace, and fakes on PATH:
#   west    run by the fake python (its "#!" line); "list" prints nothing
#   python  -c CODE MOD... prints the MODs named in FAKE_PY_MISSING
#   cmake   records its arguments; fails when the filter holds FAILME
#   ninja   writes zephyr/zephyr.bin and zephyr/.config
R=$tmp/repo
mkdir -p "$R/tools/cts" "$R/driver/src/fw" "$tmp/bin" "$tmp/py" "$tmp/ws/zephyr" \
	"$tmp/work/cts" "$tmp/work/build/modules/gles2"
cp "$here/imx95-deqp-images.sh" "$here/deqp-tree-images.sh" "$here/zephyr-modules.sh" "$R/tools/cts/"
printf 'import sys\nsys.exit(0)\n' > "$R/tools/cts/check-deqp-images.py"
: > "$R/driver/src/fw/mali_csffw_blob.h"
: > "$tmp/work/build/modules/gles2/libdeqp-gles2-package.a"
cat > "$tmp/py/python" <<'EOF'
#!/bin/sh
if [ "${1:-}" = -c ]; then
	shift 2; m=
	for x in "$@"; do case " ${FAKE_PY_MISSING:-} " in *" $x "*) m="$m $x" ;; esac; done
	echo "${m# }"; exit 0
fi
exec sh "$@"
EOF
printf '#!%s\n[ "$1" = list ] && exit 0\nexit 1\n' "$tmp/py/python" > "$tmp/bin/west"
cat > "$tmp/bin/cmake" <<'EOF'
#!/bin/sh
for a in "$@"; do [ "$prev" = -B ] && d=$a; prev=$a; done
mkdir -p "$d"
printf '%s\n' "$@" > "$d/cmake.args"
printf '  DEFINES = -DVI95_DEQP_BUILD=\\"fake-vi95\\"\n' > "$d/build.ninja"
case "$*" in *FAILME*) echo "fake cmake: failing" >&2; exit 1 ;; esac
exit 0
EOF
cat > "$tmp/bin/ninja" <<'EOF'
#!/bin/sh
mkdir -p "$2/zephyr"
cp "$2/cmake.args" "$2/zephyr/zephyr.bin"
: > "$2/zephyr/.config"
EOF
chmod +x "$tmp/py/python" "$tmp/bin/west" "$tmp/bin/cmake" "$tmp/bin/ninja"
printf '# image A1: x\ndEQP-GLES2.a.*\n# image B2: y\ndEQP-GLES2.FAILME.*\n# image C3: z\ndEQP-GLES2.c.*\n' > "$tmp/one.txt"
printf '# image A1: x\ndEQP-GLES2.FAILME.a\n# image B2: y\ndEQP-GLES2.FAILME.b\n' > "$tmp/all.txt"
printf '# image A1: x\ndEQP-GLES2.a.*\n# image C3: z\ndEQP-GLES2.c.*\n' > "$tmp/good.txt"
PV=$R/tools/cts/imx95-deqp-images.sh
build() { # build OUT ARGS...: the wrapper with the fakes; stdout, stderr to $tmp/OUT.{out,err}
	o=$1; shift
	env -u WEST_VENV -u DEQP_MODULE PATH="$tmp/bin:$PATH" ZEPHYR_WS="$tmp/ws" DEQP_WORK="$tmp/work" \
		bash "$PV" "$@" > "$tmp/$o.out" 2> "$tmp/$o.err"
}

# a good build: exit 0, both images, WEST_PYTHON is west's interpreter
build good "$tmp/good.txt" "$tmp/igood"
rc=$?
[ "$rc" = 0 ] && grep -q '^A1 rc=0 ' "$tmp/igood/A1.built" && grep -q '^C3 rc=0 ' "$tmp/igood/C3.built"
check $? "(e) every image built: exit 0, A1 and C3 rc=0 (rc=$rc)"
grep -qxF -- "-DWEST_PYTHON=$tmp/py/python" "$tmp/igood/A1/cmake.args"
check $? "(e) cmake gets -DWEST_PYTHON=<the python west runs with>"

# every image failing (2026-12-06: all 76 failed, exit 0). No option: the
# first failure stops the build, B2 is recorded stopped
build all0 "$tmp/all.txt" "$tmp/iall0"
rc=$?
[ "$rc" = 1 ] && grep -q '^A1 rc=1 ' "$tmp/iall0/A1.built" && grep -q '^B2 rc=stopped ' "$tmp/iall0/B2.built"
check $? "(e) every image failing, no option: exit 1, A1 rc=1, B2 rc=stopped (rc=$rc)"
# --keep-going: each image tried, each failing
build all --keep-going "$tmp/all.txt" "$tmp/iall"
rc=$?
[ "$rc" = 1 ]
check $? "(e) every image failing: exit 1 (rc=$rc)"
grep -q 'imx95-deqp-images: 2 of 2 image(s) not built:' "$tmp/all.err" &&
	grep -q "^  A1 rc=1 log $tmp/iall/A1.log" "$tmp/all.err" && grep -q "^  B2 rc=1 log $tmp/iall/B2.log" "$tmp/all.err"
check $? "(e) every image failing: stderr counts them and names each with its log"

# one image failing, no option: B2 stops the build, C3 is recorded stopped
build one "$tmp/one.txt" "$tmp/ione"
rc=$?
[ "$rc" = 1 ]
check $? "(e) one image failing: exit 1 (rc=$rc)"
grep -q '^A1 rc=0 ' "$tmp/ione/A1.built" && grep -q '^B2 rc=1 ' "$tmp/ione/B2.built" &&
	grep -q '^C3 rc=stopped ' "$tmp/ione/C3.built" && [ ! -e "$tmp/ione/C3" ]
check $? "(e) one image failing: A1 rc=0, B2 rc=1, C3 rc=stopped and not built"
grep -q '2 of 3 image(s) not built' "$tmp/one.err" && grep -q 'stopped at B2' "$tmp/one.err"
check $? "(e) one image failing: stderr names B2 and C3 and says where it stopped"

# one image failing with --keep-going: C3 is built, the exit still says B2 is missing
build onek --keep-going "$tmp/one.txt" "$tmp/ionek"
rc=$?
[ "$rc" = 1 ] && grep -q '^C3 rc=0 ' "$tmp/ionek/C3.built"
check $? "(e) --keep-going: C3 built after B2 failed, exit still 1 (rc=$rc)"
grep -q '1 of 3 image(s) not built' "$tmp/onek.err" && grep -q "^  B2 rc=1 " "$tmp/onek.err"
check $? "(e) --keep-going: stderr names B2 only"

# the wrong python: west's interpreter has no jsonschema; stop before any image
FAKE_PY_MISSING=jsonschema build nopy "$tmp/good.txt" "$tmp/inopy"
rc=$?
[ "$rc" = 2 ] && [ ! -e "$tmp/inopy" ]
check $? "(e) a python without jsonschema: exit 2 before the first image, nothing built (rc=$rc)"
grep -q "the python west runs with ($tmp/py/python) cannot import: jsonschema" "$tmp/nopy.err"
check $? "(e) the refusal names the interpreter and the missing module"
# west whose interpreter cannot be told: refused the same way
printf '#!/bin/sh\nexec %s "$@"\n' "$tmp/bin/west" > "$tmp/py/west-wrap"
mkdir -p "$tmp/bin2" && cp "$tmp/bin/cmake" "$tmp/bin/ninja" "$tmp/bin2/" && cp "$tmp/py/west-wrap" "$tmp/bin2/west" && chmod +x "$tmp/bin2/west"
env -u WEST_VENV -u DEQP_MODULE PATH="$tmp/bin2:$PATH" ZEPHYR_WS="$tmp/ws" DEQP_WORK="$tmp/work" \
	bash "$PV" "$tmp/good.txt" "$tmp/iwrap" > /dev/null 2> "$tmp/wrap.err"
rc=$?
[ "$rc" = 2 ] && [ ! -e "$tmp/iwrap" ] && grep -q 'cannot tell which python' "$tmp/wrap.err"
check $? "(e) a west whose interpreter cannot be read: exit 2, nothing built (rc=$rc)"

# (f) a build with the switch: cmake gets the conf fragment
MALI_SHADER_NIR=0 build nir "$tmp/good.txt" "$tmp/inir"
rc=$?
[ "$rc" = 0 ] && grep -qxF -- "-DEXTRA_CONF_FILE=old-walks.conf" "$tmp/inir/A1/cmake.args"
check $? "(f) MALI_SHADER_NIR=0 build: cmake gets -DEXTRA_CONF_FILE=old-walks.conf (rc=$rc)"
grep -q 'old-walks' "$tmp/igood/A1/cmake.args"
[ $? -ne 0 ]
check $? "(f) the default build's cmake arguments have no old-walks.conf"

echo "$pass ok, $fail failed"
[ "$fail" = 0 ]
