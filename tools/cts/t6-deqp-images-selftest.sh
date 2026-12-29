#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/cts/t6-deqp-images.sh: --plan (every row of the fixture
# table, testdata/t6-deqp-images/tree.txt, rows of mali-gles2-tree.txt,
# resolves; the environment is checked by name, a set value is never printed;
# unknown rows, missing names, a bad DEQP_MODULE, a bad table, a row with
# cmake arguments of its own and a row longer than the slot are refused; the
# one image's commands and each row's slot write and paths are printed;
# nothing is built), that every row of mali-gles2-tree.txt fits the slot that
# driver/samples/zephyr/deqp/boards/nanopc_t6.conf gives the image, and the
# build against a fake builder (T6_DEQP_BUILDER) that makes a synthetic image
# with a real case slot: the builder is called once per directory, for the one
# image (label base), never per row; each row's image is that image with the
# row's filter in the slot (read back with mp2-deqp-slot.py) and no other
# byte changed; a row the slot refuses, an image that was not built, the
# SHA256SUMS and COMMIT a build leaves for driver/tools/uboot-t6/preflight.sh
# and preflight.sh on the result. Needs no toolchain, no west workspace and
# no board; labels and lengths are read from the tables and the conf, so a
# row moved, renamed or grown changes nothing here.
# tools/check_selftests.py gives this file its row in the gate.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
T=$HERE/testdata/t6-deqp-images/tree.txt
S=$HERE/t6-deqp-images.sh
W=$(mktemp -d "${TMPDIR:-/tmp}/t6plan.XXXXXX") || exit 1
trap 'rm -rf "$W"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
unset DEQP_MODULE DEQP_STAGE1
# Values no test may ever see on stdout or stderr of the script under test.
EWS=planws7c4e ESDK=plansdk7c4e EWORK=planwork7c4e
export ZEPHYR_WS=$EWS ZEPHYR_SDK_INSTALL_DIR=$ESDK DEQP_WORK=$EWORK

# every "# image <LABEL>:" label, as the builder reads it
labels=$(awk '/^# image [A-Za-z0-9]+:/ { l = $3; sub(/:$/, "", l); print l }' "$T")
[ -n "$labels" ] || { echo "no image row in $T"; exit 1; }
first=${labels%%$'\n'*}

out=$("$S" --plan "$T" "$W/img" "$first" 2>"$W/err"); rc=$?
if [ $rc = 0 ]; then ok "a known row: exit 0"; else bad "known row: rc $rc: $(cat "$W/err")"; fi
if grep -q "^$first: filter " <<<"$out" && grep -q "cmake .*-B $W/img/base -DBOARD=nanopc_t6 " <<<"$out" &&
	grep -q "ninja -C $W/img/base\$" <<<"$out" &&
	grep -q "slot: .*mp2-deqp-slot.py write $W/img/base/zephyr/zephyr.bin --filter .* -o $W/img/$first/zephyr/zephyr.bin\$" <<<"$out" &&
	grep -q "$W/img/$first/zephyr/zephyr.bin" <<<"$out" &&
	grep -q "$W/img/$first.built" <<<"$out" && grep -q "$W/img/$first.log" <<<"$out" &&
	grep -q -- "-DCONFIG_DEQP_CASE=" <<<"$out"; then
	ok "the one image's cmake and ninja commands, the row's slot write and its image, .built and log paths are printed"
else bad "plan output: $(head -4 <<<"$out")"; fi
if [ "$(grep -c 'cmake ' <<<"$out")" = 1 ] && ! grep -q "cmake .*-B $W/img/$first " <<<"$out"; then
	ok "--plan: one cmake line, for the image, none for a row"
else bad "--plan: per-row cmake lines: $(grep 'cmake ' <<<"$out" | head -3)"; fi
if grep -q "$EWS\|$ESDK\|$EWORK" <<<"$out$(cat "$W/err")"; then
	bad "a value of the environment was printed"
else ok "the environment is named, never valued"; fi
if [ ! -e "$W/img" ]; then ok "nothing is built"; else bad "--plan created $W/img"; fi

all=$("$S" --plan "$T" "$W/img" 2>/dev/null); rc=$?
if [ $rc = 0 ]; then ok "no LABEL: exit 0 (all rows)"; else bad "no LABEL: rc $rc"; fi
rowsok=1
for l in $labels; do
	c=$(grep -c "^$l: filter " <<<"$all")
	[ "$c" = 1 ] || { bad "row $l: $c plan lines, want 1"; rowsok=0; }
done
[ $rowsok = 1 ] && ok "every label of $T names exactly one plan row ($(printf '%s\n' "$labels" | grep -c .) rows)"
if [ "$(grep -c 'cmake ' <<<"$all")" = 1 ] && [ "$(grep -c 'ninja -C ' <<<"$all")" = 1 ]; then
	ok "--plan of every row: still one cmake and one ninja command"
else bad "--plan of every row: $(grep -c 'cmake ' <<<"$all") cmake lines"; fi

"$S" --plan "$T" "$W/img" NOSUCHROW >"$W/o" 2>"$W/err"; rc=$?
if [ $rc != 0 ] && grep -q "unknown row NOSUCHROW" "$W/err"; then
	ok "an unknown row: refused, named"
else bad "unknown row: rc $rc: $(cat "$W/err")"; fi
"$S" --plan "$T" "$W/img" "$first" NOSUCHROW >"$W/o" 2>"$W/err"; rc=$?
if [ $rc != 0 ] && grep -q "unknown row NOSUCHROW" "$W/err"; then
	ok "an unknown row beside a known one: refused, named"
else bad "mixed rows: rc $rc: $(cat "$W/err")"; fi

for v in ZEPHYR_WS ZEPHYR_SDK_INSTALL_DIR DEQP_WORK; do
	env -u "$v" "$S" --plan "$T" "$W/img" "$first" >"$W/o" 2>"$W/err"; rc=$?
	if [ $rc != 0 ] && grep -q "$v is not set" "$W/err" &&
		! grep -q "$EWS\|$ESDK\|$EWORK" "$W/err"; then
		ok "a missing $v: refused, named, unvalued"
	else bad "missing $v: rc $rc: $(cat "$W/err")"; fi
done
env -u DEQP_WORK DEQP_STAGE1=$W/stage1 "$S" --plan "$T" "$W/img" "$first" >"$W/o" 2>"$W/err"; rc=$?
if [ $rc != 0 ] && grep -q "DEQP_WORK is not set" "$W/err" && grep -q "DEQP_STAGE1 is set" "$W/err"; then
	ok "DEQP_STAGE1 alone: refused, and the message points at DEQP_WORK"
else bad "DEQP_STAGE1 alone: rc $rc: $(cat "$W/err")"; fi

out=$(DEQP_MODULE=gles3 "$S" --plan "$T" "$W/img" "$first" 2>"$W/err"); rc=$?
if [ $rc = 0 ] && grep -q -- "-DDEQP_MODULE=gles3" <<<"$out" && grep -q -- "--gles3" <<<"$out"; then
	ok "DEQP_MODULE=gles3: its cmake arguments and the --gles3 check are in the plan"
else bad "DEQP_MODULE=gles3: rc $rc: $(head -3 <<<"$out") $(cat "$W/err")"; fi
DEQP_MODULE=gl3 "$S" --plan "$T" "$W/img" "$first" >"$W/o" 2>"$W/err"; rc=$?
if [ $rc != 0 ] && grep -q "DEQP_MODULE must be gles2 or gles3" "$W/err"; then
	ok "a bad DEQP_MODULE: refused"
else bad "bad DEQP_MODULE: rc $rc: $(cat "$W/err")"; fi

# a row with cmake arguments of its own (a texture-2048.conf marker) cannot
# be a slot payload of the one image: refused by --plan and by the build,
# the row named, nothing built
printf '# image A1: x\ndEQP-GLES2.a.*\n# image B7: y (with texture-2048.conf)\ndEQP-GLES2.b.*\n' > "$W/tex.txt"
"$S" --plan "$W/tex.txt" "$W/img" >"$W/o" 2>"$W/err"; rc=$?
if [ $rc = 2 ] && grep -q "row B7 has cmake arguments of its own" "$W/err"; then
	ok "--plan: a row with its own cmake arguments is refused, named"
else bad "texture row plan: rc $rc: $(cat "$W/err")"; fi
"$S" --plan "$W/tex.txt" "$W/img" A1 >"$W/o" 2>"$W/err"; rc=$?
[ $rc = 0 ] && ok "--plan: the other rows of such a table still plan" || bad "texture table, row A1: rc $rc: $(cat "$W/err")"
"$S" "$W/tex.txt" "$W/imgt" >"$W/o" 2>"$W/err"; rc=$?
if [ $rc = 2 ] && grep -q "row B7 has cmake arguments of its own" "$W/err" && [ ! -e "$W/imgt" ]; then
	ok "build: a row with its own cmake arguments is refused before the image, nothing written"
else bad "texture row build: rc $rc: $(cat "$W/err")"; fi
printf '# image base: x\ndEQP-GLES2.a.*\n' > "$W/base.txt"
"$S" --plan "$W/base.txt" "$W/img" >"$W/o" 2>"$W/err"; rc=$?
[ $rc = 2 ] && grep -q "labelled base" "$W/err" && ok "a row labelled base (the image's own name) is refused" || bad "row base: rc $rc: $(cat "$W/err")"

# the slot of the image: the board's conf turns it on and every row of the
# repository's Mali table fits its room (the lengths and the room are read
# here, nothing is pinned); a row one byte too long is refused, named
CONF=$HERE/../../driver/samples/zephyr/deqp/boards/nanopc_t6.conf
MT=$HERE/mali-gles2-tree.txt
SIZE=$(sed -n 's/^CONFIG_DEQP_CASE_SLOT_SIZE=\([0-9][0-9]*\)$/\1/p' "$CONF" | tail -1)
LONG=$(awk '/^# image [A-Za-z0-9]+:/ { getline f; print length(f) }' "$MT" | sort -n | tail -1)
if grep -qx 'CONFIG_DEQP_CASE_SLOT=y' "$CONF" && [ -n "$SIZE" ] && [ -n "$LONG" ] && [ "$LONG" -lt "$SIZE" ]; then
	ok "nanopc_t6.conf: the case slot is on and holds the longest row of mali-gles2-tree.txt ($LONG of $((SIZE - 1)) bytes)"
else bad "nanopc_t6.conf: slot size '${SIZE:-unset}', longest row '${LONG:-none}'"; fi
out=$("$S" --plan "$MT" "$W/img" 2>"$W/err"); rc=$?
if [ $rc = 0 ] && grep -q "the longest selected filter is $LONG bytes" <<<"$out"; then
	ok "--plan of mali-gles2-tree.txt: every row fits the slot, the longest named"
else bad "--plan of mali-gles2-tree.txt: rc $rc: $(cat "$W/err")"; fi
python3 -I -c 'import sys; print("# image A1: x\ndEQP-GLES2.a.*\n# image L9: y\n" + ",".join(["dEQP-GLES2.l.x"] * (int(sys.argv[1]) // 15 + 1)))' "$SIZE" > "$W/long.txt"
"$S" --plan "$W/long.txt" "$W/img" >"$W/o" 2>"$W/err"; rc=$?
if [ $rc = 2 ] && grep -q "row L9: its filter is [0-9]* bytes, the slot holds $((SIZE - 1))" "$W/err"; then
	ok "a row longer than the slot: refused before building, named"
else bad "long row: rc $rc: $(cat "$W/err")"; fi

"$S" --plan "$W/none.txt" "$W/img" >"$W/o" 2>"$W/err"; rc=$?
[ $rc != 0 ] && ok "a missing table: refused" || bad "missing table: rc $rc"
printf '# image A1: x\ndEQP-GLES2.a.*\ndEQP-GLES2.b.*\n' > "$W/nolabel.txt"
"$S" --plan "$W/nolabel.txt" "$W/img" >"$W/o" 2>"$W/err"; rc=$?
if [ $rc != 0 ] && grep -q "filter line without a label" "$W/err"; then
	ok "a filter line without a label: refused, the line named"
else bad "no-label line: rc $rc: $(cat "$W/err")"; fi
"$S" --plan >"$W/o" 2>"$W/err"; rc=$?
[ $rc != 0 ] && ok "--plan without arguments: refused with the usage" || bad "--plan alone: rc $rc"

# --dry-run is the builder's pass-through: rows, no environment, nothing built
out=$(env -u ZEPHYR_WS -u DEQP_WORK "$S" --dry-run "$T" "$W/img2" 2>"$W/err"); rc=$?
if [ $rc = 0 ] && [ "$(grep -c '^[A-Za-z0-9]* dEQP-GLES2' <<<"$out")" = "$(printf '%s\n' "$labels" | grep -c .)" ] &&
	[ ! -e "$W/img2" ]; then
	ok "--dry-run still names every row with its filter, no environment, nothing built"
else bad "--dry-run: rc $rc: $(cat "$W/err")"; fi


# The build, against a fake builder (T6_DEQP_BUILDER) in deqp-tree-images.sh's
# form. Its dry run resolves a table as the real one does ("<LABEL> <filter>");
# a build makes, per row of the table it is given, a synthetic image with one
# case slot laid out as src/main.cpp lays it out (room FAKE_ROOM, default 4096)
# and the builder's .built line, and logs every call's table rows to
# $W/calls. FAKE_BUILDER_RC: refuse with that code; FAKE_BUILDER_FAIL=1: the
# image is not built (rc=1, as a failed ninja).
cat > "$W/fake-builder.sh" <<'EOF'
#!/bin/bash
# fake deqp-tree-images.sh: nanopc_t6 [--dry-run] [--keep-going] <table> <img-dir> [LABEL...]
shift
dry=; [ "${1:-}" = --dry-run ] && { dry=1; shift; }
[ "${1:-}" = --keep-going ] && shift
tab=$1 out=$2; shift 2
rows=$(awk '/^# image [A-Za-z0-9]+:/ { l = $3; sub(/:$/, "", l); getline f; print l " " f }' "$tab")
if [ $# -gt 0 ]; then rows=$(for l in "$@"; do grep "^$l " <<<"$rows"; done); fi
# the image-wide switch shows in the dry run as the real builder shows it
if [ -n "$dry" ]; then
	if [ "${MALI_SHADER_NIR:-1}" = 0 ]; then sed 's/$/ [-DEXTRA_CONF_FILE=old-walks.conf]/' <<<"$rows"; else printf '%s\n' "$rows"; fi
	exit 0
fi
[ -n "${FAKE_BUILDER_RC:-}" ] && { echo "fake builder: refused (rc $FAKE_BUILDER_RC)" >&2; exit "$FAKE_BUILDER_RC"; }
printf 'call:%s\n' "$(cut -d' ' -f1 <<<"$rows" | tr '\n' ' ')" >> "$FAKE_CALLS"
brc=0
while read -r l f; do
	if [ -e "$out/$l" ]; then echo "$l rc=exists sha256=none build=none" > "$out/$l.built"; brc=1; continue; fi
	mkdir -p "$out/$l/zephyr"
	printf 'build zephyr/zephyr.elf: link\n  DEFINES = -DT6_DEQP_BUILD=\\"fake-t6\\"\n' > "$out/$l/build.ninja"
	echo "fake build of $l: $f" > "$out/$l.log"
	if [ "${FAKE_BUILDER_FAIL:-}" = 1 ]; then echo "$l rc=1 sha256=none build=none" > "$out/$l.built"; brc=1; continue; fi
	python3 -I -c '
import os, struct, sys
room = int(sys.argv[2])
blk = struct.pack("<24sIiI", b"yakogl-deqp-case-slot/1\0", room, -1, 0) + b"\0" * room
open(sys.argv[1], "wb").write(os.urandom(3000) + blk + os.urandom(2000))' "$out/$l/zephyr/zephyr.bin" "${FAKE_ROOM:-4096}"
	# the resolved Kconfig, as a real build leaves it: the shader NIR symbol
	# set by default, not set when MALI_SHADER_NIR=0 (old-walks.conf) reached
	# the build (FAKE_NIR_LOST=1: the switch did not reach it, either way)
	if { [ "${MALI_SHADER_NIR:-1}" = 0 ] && [ "${FAKE_NIR_LOST:-}" = 1 ]; } ||
		{ [ "${MALI_SHADER_NIR:-1}" != 0 ] && [ "${FAKE_NIR_LOST:-}" != 1 ]; }; then
		echo 'CONFIG_YAKOGL_MALI_SHADER_NIR=y' > "$out/$l/zephyr/.config"
	else
		echo '# CONFIG_YAKOGL_MALI_SHADER_NIR is not set' > "$out/$l/zephyr/.config"
	fi
	echo "$l rc=0 sha256=$(sha256sum "$out/$l/zephyr/zephyr.bin" | cut -d' ' -f1) build=fake-t6" > "$out/$l.built"
done <<<"$rows"
exit $brc
EOF
chmod +x "$W/fake-builder.sh"
export T6_DEQP_BUILDER=$W/fake-builder.sh FAKE_CALLS=$W/calls
printf '# image A1: x\ndEQP-GLES2.a.*\n# image B2: y\ndEQP-GLES2.b.*,dEQP-GLES2.c.d\n' > "$W/fake.txt"
HEAD_SHA=$(git -C "$HERE/../.." rev-parse HEAD)
SLOT=$HERE/mp2-deqp-slot.py
# slotfilter IMAGE: the filter in the image's slot
slotfilter() { python3 -I "$SLOT" show "$1" 2>/dev/null | sed -n 's/^  //p' | paste -sd, -; }
# same_outside A B: A and B differ only inside the case slot
same_outside() {
	python3 -I - "$1" "$2" <<'PY'
import sys
a = open(sys.argv[1], "rb").read(); b = open(sys.argv[2], "rb").read()
m = b"yakogl-deqp-case-slot/1\0"; at = a.find(m)
size = int.from_bytes(a[at + 24:at + 28], "little"); end = at + 36 + size
sys.exit(0 if at >= 0 and len(a) == len(b) and a[:at] == b[:at] and a[end:] == b[end:] else 1)
PY
}

# --dry-run stays the builder's output byte for byte (images-selftest.sh 7f
# compares it to the table): no "would write" line, nothing on disk.
out=$("$S" --dry-run "$W/fake.txt" "$W/img3" A1 B2 2>&1); rc=$?
if [ $rc = 0 ] && [ "$out" = "$(printf 'A1 dEQP-GLES2.a.*\nB2 dEQP-GLES2.b.*,dEQP-GLES2.c.d')" ] &&
	[ ! -e "$W/img3" ] && [ ! -e "$W/calls" ]; then
	ok "--dry-run: the builder's lines exactly, nothing written, nothing built"
else bad "--dry-run with a builder seam: rc $rc: $out"; fi

# one build of two rows: the builder is called once, for the image (base),
# never for a row; each row's image is base's with the row's filter in the
# slot and no other byte changed
: > "$W/calls"
out=$("$S" "$W/fake.txt" "$W/img3" 2>"$W/err"); rc=$?
if [ $rc = 0 ] && [ "$(cat "$W/calls")" = "call:base " ]; then
	ok "a build of every row: one builder call, for the one image (base), none per row"
else bad "builder calls: rc $rc: $(cat "$W/calls") $(cat "$W/err")"; fi
rowsok=1
for l in A1 B2; do
	want=$(awk -v l="$l" '$0 ~ "^# image " l ":" { getline f; print f }' "$W/fake.txt")
	img=$W/img3/$l/zephyr/zephyr.bin
	[ "$(slotfilter "$img")" = "$want" ] || { bad "$l: slot holds '$(slotfilter "$img")', want '$want'"; rowsok=0; }
	same_outside "$W/img3/base/zephyr/zephyr.bin" "$img" || { bad "$l: bytes outside the slot differ from the image"; rowsok=0; }
	grep -qx "$l rc=0 sha256=$(sha256sum "$img" | cut -d' ' -f1) build=fake-t6" "$W/img3/$l.built" ||
		{ bad "$l.built: $(cat "$W/img3/$l.built" 2>&1)"; rowsok=0; }
	[ "$(readlink "$W/img3/$l/build.ninja")" = ../base/build.ninja ] && [ -f "$W/img3/$l/build.ninja" ] ||
		{ bad "$l/build.ninja is not a link to the image's"; rowsok=0; }
done
[ $rowsok = 1 ] && ok "each row's image: the image with the row's filter in its slot (read back), nothing else changed; its .built line in the builder's form; build.ninja the image's"
[ -z "$(slotfilter "$W/img3/base/zephyr/zephyr.bin")" ] && ok "the image itself keeps its slot unwritten" || bad "base slot written"
want=$(cd "$W/img3" && sha256sum base/zephyr/zephyr.bin A1/zephyr/zephyr.bin B2/zephyr/zephyr.bin)
if [ "$(cat "$W/img3/SHA256SUMS")" = "$want" ] &&
	[ "$(cat "$W/img3/COMMIT")" = "$HEAD_SHA" ] && grep -qxE '[0-9a-f]{40}' "$W/img3/COMMIT"; then
	ok "a build writes SHA256SUMS (sha256sum format, the image and both rows) and COMMIT (the full HEAD sha)"
else bad "sums: $(cat "$W/img3/SHA256SUMS" 2>&1)"; fi

out=$("$S" --plan "$W/fake.txt" "$W/img3" A1 2>&1); rc=$?
if [ $rc = 0 ] && grep -q "^base: the image of this directory is built and is reused" <<<"$out" && ! grep -q 'cmake ' <<<"$out"; then
	ok "--plan over a directory with its image: says it is reused, no cmake line"
else bad "plan reuse: rc $rc: $out"; fi

# a later selective call into the same directory reuses the image: no builder
# call; SHA256SUMS is merged (the selected rows' and base's lines replaced,
# the others kept); an existing row directory is refused, never reused
printf '# image A1: x\ndEQP-GLES2.a.*\n# image B2: y\ndEQP-GLES2.b.*,dEQP-GLES2.c.d\n# image C3: z\ndEQP-GLES2.e.*\n' > "$W/fake3.txt"
printf 'deadbeef  OLD/zephyr/zephyr.bin\n0000  A1/zephyr/zephyr.bin\n' >> "$W/img3/SHA256SUMS"
: > "$W/calls"
out=$("$S" "$W/fake3.txt" "$W/img3" C3 2>"$W/err"); rc=$?
if [ $rc = 0 ] && [ ! -s "$W/calls" ] && grep -q "reused" <<<"$out" &&
	[ "$(slotfilter "$W/img3/C3/zephyr/zephyr.bin")" = 'dEQP-GLES2.e.*' ]; then
	ok "a later selective call: the image of the directory is reused (no build), the new row written"
else bad "reuse: rc $rc: calls $(cat "$W/calls"): $out $(cat "$W/err")"; fi
if grep -qx 'deadbeef  OLD/zephyr/zephyr.bin' "$W/img3/SHA256SUMS" && grep -q '  C3/zephyr/zephyr.bin$' "$W/img3/SHA256SUMS" &&
	[ "$(grep -c '  base/zephyr/zephyr.bin$' "$W/img3/SHA256SUMS")" = 1 ]; then
	ok "SHA256SUMS is merged: the selected label's and the image's lines replaced, the others kept"
else bad "merge: $(cat "$W/img3/SHA256SUMS")"; fi
out=$("$S" "$W/fake3.txt" "$W/img3" A1 2>"$W/err"); rc=$?
if [ $rc = 1 ] && grep -q '^A1 rc=exists ' "$W/img3/A1.built" && grep -q "A1 rc=exists" "$W/err"; then
	ok "an existing row directory: rc=exists, exit 1, never reused"
else bad "existing row: rc $rc: $(cat "$W/img3/A1.built") $(cat "$W/err")"; fi
# a recorded image whose bytes changed is not reused: the builder is asked,
# and it refuses the existing directory
echo x >> "$W/img3/base/zephyr/zephyr.bin"
: > "$W/calls"
out=$("$S" "$W/fake3.txt" "$W/img3" C3 2>"$W/err"); rc=$?
[ $rc = 1 ] && [ "$(cat "$W/calls")" = "call:base " ] && ok "an image whose sha256 is not its base.built's is not reused" \
	|| bad "changed base: rc $rc: $(cat "$W/calls") $(cat "$W/err")"

# a row the slot refuses (its filter is longer than the image's room, or not
# a dEQP pattern): rc=slot with the tool's message in its log; without
# --keep-going the rows after it are rc=stopped, with it they are written
printf '# image A1: x\ndEQP-GLES2.a.*\n# image X5: y\nnotdeqp.*\n# image C3: z\ndEQP-GLES2.e.*\n' > "$W/bad.txt"
out=$("$S" "$W/bad.txt" "$W/img4" 2>"$W/err"); rc=$?
if [ $rc = 1 ] && grep -q '^X5 rc=slot ' "$W/img4/X5.built" && grep -q 'does not start with dEQP-' "$W/img4/X5.log" &&
	grep -q '^C3 rc=stopped ' "$W/img4/C3.built" && grep -q '^A1 rc=0 ' "$W/img4/A1.built" &&
	[ "$(cut -d' ' -f3 "$W/img4/SHA256SUMS" | tr '\n' ' ')" = "base/zephyr/zephyr.bin A1/zephyr/zephyr.bin " ] &&
	grep -q "X5 is not listed" "$W/err"; then
	ok "a row the slot refuses: rc=slot, its log says why, the rows after it stopped, exit 1, left out of SHA256SUMS"
else bad "slot refusal: rc $rc: $(cat "$W/img4"/*.built) $(cat "$W/err")"; fi
out=$(FAKE_ROOM=8 "$S" --keep-going "$W/fake.txt" "$W/img5" 2>"$W/err"); rc=$?
if [ $rc = 1 ] && grep -q '^A1 rc=slot ' "$W/img5/A1.built" && grep -q '^B2 rc=slot ' "$W/img5/B2.built" &&
	grep -q 'CONFIG_DEQP_CASE_SLOT_SIZE' "$W/img5/B2.log"; then
	ok "--keep-going: every row tried; an image whose slot is smaller than the row: rc=slot, named"
else bad "keep-going: rc $rc: $(cat "$W/img5"/*.built) $(cat "$W/err")"; fi

# the image not built: every selected row gets rc=no_base (a tree that waits
# for its .built file goes on), exit 1; the two files are still written
out=$(FAKE_BUILDER_FAIL=1 "$S" "$W/fake.txt" "$W/img6" 2>"$W/err"); rc=$?
if [ $rc = 1 ] && grep -q '^A1 rc=no_base ' "$W/img6/A1.built" && grep -q '^B2 rc=no_base ' "$W/img6/B2.built" &&
	[ ! -s "$W/img6/SHA256SUMS" ] && [ "$(cat "$W/img6/COMMIT")" = "$HEAD_SHA" ] && grep -q "the image was not built" "$W/err"; then
	ok "the image not built: every row rc=no_base, exit 1, nothing listed in SHA256SUMS"
else bad "no base: rc $rc: $(cat "$W/img6"/*.built 2>&1) $(cat "$W/err")"; fi

# a different commit in COMMIT: exit 2, nothing built or changed
mkdir -p "$W/img7"
echo 0123456789abcdef0123456789abcdef01234567 > "$W/img7/COMMIT"
: > "$W/calls"
out=$("$S" "$W/fake.txt" "$W/img7" A1 2>"$W/err"); rc=$?
if [ $rc = 2 ] && grep -q "fresh directory" "$W/err" && [ ! -e "$W/img7/A1" ] && [ ! -s "$W/calls" ] &&
	[ "$(cat "$W/img7/COMMIT")" = 0123456789abcdef0123456789abcdef01234567 ]; then
	ok "a COMMIT of another commit: exit 2, 'use a fresh directory', nothing built or rewritten"
else bad "commit mismatch: rc $rc: $(cat "$W/err")"; fi
out=$("$S" --plan "$W/fake.txt" "$W/img7" A1 2>&1); rc=$?
if [ $rc = 0 ] && grep -q "would be refused" <<<"$out"; then ok "--plan says the mismatch would be refused"
else bad "plan mismatch: rc $rc: $out"; fi

# a builder that refuses: its exit code, nothing written
out=$(FAKE_BUILDER_RC=3 "$S" "$W/fake.txt" "$W/img8" A1 2>"$W/err"); rc=$?
if [ $rc = 3 ] && [ ! -e "$W/img8" ]; then
	ok "a refused build (rc 3): the code stands, no SHA256SUMS, no COMMIT"
else bad "refused build: rc $rc: $(cat "$W/err")"; fi
"$S" "$W/fake.txt" "$W/img8" NOSUCHROW >"$W/o" 2>"$W/err"; rc=$?
[ $rc = 2 ] && grep -q "unknown row NOSUCHROW" "$W/err" && [ ! -e "$W/img8" ] && ok "build: an unknown row is refused before the image" \
	|| bad "build unknown row: rc $rc: $(cat "$W/err")"

# preflight.sh reads exactly this layout: preflight-selftest.sh proves the
# checker; this is the contract between the two scripts (the image's own
# directory, base/, is checked like a row). The build commit must be
# reachable from origin/main of the repository preflight runs against, so a
# throw-away repository lends its HEAD as the COMMIT (the script's own COMMIT
# line was checked against the real HEAD above).
R=$W/prepo
git init -q "$R"
echo 'records/*' > "$R/.gitignore"
git -C "$R" -c user.name=t -c user.email=t@t -c commit.gpgsign=false commit -q --allow-empty -m one
git -C "$R" update-ref refs/remotes/origin/main HEAD
"$S" "$W/fake.txt" "$W/img9" > /dev/null 2>&1
git -C "$R" rev-parse HEAD > "$W/img9/COMMIT"
pf=$(env -i PATH="$PATH" HOME="$W" PREFLIGHT_REPO="$R" T6_UART=x T6_HAND=x \
	bash "$HERE/../../driver/tools/uboot-t6/preflight.sh" "$W/img9" 2>&1)
if grep -q "^ok   c: A1/zephyr/zephyr.bin exists, sha256 matches" <<<"$pf" &&
	grep -q "^ok   c: B2/zephyr/zephyr.bin exists, sha256 matches" <<<"$pf" &&
	grep -q "^ok   c: base/zephyr/zephyr.bin exists, sha256 matches" <<<"$pf" &&
	grep -q "^ok   c: build commit" <<<"$pf" && ! grep -q '^FAIL c:' <<<"$pf"; then
	ok "preflight.sh accepts the layout, the SHA256SUMS and (a reachable) COMMIT of a build"
else bad "preflight: $pf"; fi

# The old walks' switch (MALI_SHADER_NIR=0; the shader NIR path is the
# default image): the image gets old-walks.conf, its .config must say so, a
# directory holds one kind of image, and --run records which kind ran
# (image-variant.txt) for t6-tree-slice.py (its own self-test reads that file
# into variant=oldwalks, and the historical variant=snir as it is).
: > "$W/calls"
out=$(MALI_SHADER_NIR=0 "$S" "$W/fake.txt" "$W/ow1" 2>"$W/err"); rc=$?
if [ $rc = 0 ] && [ "$(cat "$W/calls")" = "call:base " ] &&
	grep -qx '# CONFIG_YAKOGL_MALI_SHADER_NIR is not set' "$W/ow1/base/zephyr/.config" &&
	[ "$(slotfilter "$W/ow1/B2/zephyr/zephyr.bin")" = 'dEQP-GLES2.b.*,dEQP-GLES2.c.d' ] &&
	grep -q 'CONFIG_YAKOGL_MALI_SHADER_NIR=n' <<<"$out"; then
	ok "MALI_SHADER_NIR=0: one image, the switch reaches its .config, the rows are written from it (a row's own cmake arguments are not invented)"
else bad "MALI_SHADER_NIR=0 build: rc $rc: $out $(cat "$W/err")"; fi
out=$(MALI_SHADER_NIR=0 "$S" --dry-run "$W/fake.txt" "$W/ow0" A1 2>&1); rc=$?
[ $rc = 0 ] && [ "$out" = 'A1 dEQP-GLES2.a.* [-DEXTRA_CONF_FILE=old-walks.conf]' ] && [ ! -e "$W/ow0" ] &&
	ok "MALI_SHADER_NIR=0 --dry-run: the builder's line with the conf, nothing written" || bad "old walks dry run: rc $rc: $out"
"$S" "$W/fake.txt" "$W/def1" A1 >/dev/null 2>&1
grep -qx 'CONFIG_YAKOGL_MALI_SHADER_NIR=y' "$W/def1/base/zephyr/.config" &&
	ok "the default image has CONFIG_YAKOGL_MALI_SHADER_NIR=y" || bad "default image .config: $(cat "$W/def1/base/zephyr/.config")"
sums=$(cat "$W/def1/SHA256SUMS")
: > "$W/calls"
out=$(MALI_SHADER_NIR=0 "$S" "$W/fake.txt" "$W/def1" B2 2>"$W/err"); rc=$?
if [ $rc = 2 ] && grep -q "CONFIG_YAKOGL_MALI_SHADER_NIR=y, this call asks for n" "$W/err" && grep -q "fresh directory" "$W/err" &&
	[ ! -s "$W/calls" ] && [ ! -e "$W/def1/B2" ] && [ "$(cat "$W/def1/SHA256SUMS")" = "$sums" ]; then
	ok "MALI_SHADER_NIR=0 into a directory of the default image: exit 2, a fresh directory asked for, nothing built or rewritten"
else bad "old walks into default dir: rc $rc: $(cat "$W/err")"; fi
out=$("$S" "$W/fake.txt" "$W/ow1" A1 2>"$W/err"); rc=$?
[ $rc = 2 ] && grep -q "CONFIG_YAKOGL_MALI_SHADER_NIR=n, this call asks for y" "$W/err" &&
	ok "the default switch into a directory of the old walks' image: exit 2" || bad "default into old walks dir: rc $rc: $(cat "$W/err")"
"$S" "$W/fake.txt" "$W/def2" A1 >/dev/null 2>&1
: > "$W/calls"
out=$(MALI_SHADER_NIR=1 "$S" "$W/fake.txt" "$W/def2" B2 2>"$W/err"); rc=$?
[ $rc = 0 ] && [ ! -s "$W/calls" ] && [ -s "$W/def2/B2/zephyr/zephyr.bin" ] &&
	ok "MALI_SHADER_NIR=1 is the default image: a directory of the default image is reused" || bad "nir=1 into default dir: rc $rc: $(cat "$W/err")"
out=$("$S" --plan "$W/fake.txt" "$W/ow1" A1 2>&1); rc=$?
[ $rc = 0 ] && grep -q "^base: a build would be refused" <<<"$out" && ok "--plan says that refusal" || bad "plan kind mismatch: rc $rc: $out"
out=$(FAKE_NIR_LOST=1 MALI_SHADER_NIR=0 "$S" "$W/fake.txt" "$W/ow2" 2>"$W/err"); rc=$?
if [ $rc = 1 ] && grep -q "counted as not built" "$W/err" && grep -q "counted as not built" "$W/ow2/base.log" &&
	grep -q '^A1 rc=no_base ' "$W/ow2/A1.built" && ! grep -q '  A1/' "$W/ow2/SHA256SUMS"; then
	ok "MALI_SHADER_NIR=0 whose .config still has the symbol: the image counts as not built, every row rc=no_base"
else bad "old walks lost: rc $rc: $(cat "$W/err")"; fi
out=$(FAKE_NIR_LOST=1 "$S" "$W/fake.txt" "$W/nir2" 2>"$W/err"); rc=$?
if [ $rc = 1 ] && grep -q "counted as not built" "$W/err" && grep -q '^A1 rc=no_base ' "$W/nir2/A1.built"; then
	ok "the default image whose .config lacks the symbol: counted as not built, every row rc=no_base"
else bad "default lost: rc $rc: $(cat "$W/err")"; fi
MALI_SHADER_NIR=2 "$S" "$W/fake.txt" "$W/nir3" >"$W/o" 2>"$W/err"; rc=$?
[ $rc = 2 ] && grep -q "MALI_SHADER_NIR='2'" "$W/err" && [ ! -e "$W/nir3" ] && ok "MALI_SHADER_NIR=2: refused, nothing built" ||
	bad "nir=2: rc $rc: $(cat "$W/err")"
# --run records the kind that ran: a board.sh that runs nothing is enough
printf '#!/bin/bash
exit 0
' > "$W/board0.sh"
runrec() { env -u T6_CONSOLE_CMD -u T6_UART BOARD_HOST=selftest BOARD_UART=/dev/null KEXEC_ZEPHYR=x MMIO_RD=x \
	T6_BOARD_SH="$W/board0.sh" "$S" --run "$W/fake.txt" "$@"; }
runrec "$W/ow1" "$W/rec1" >"$W/o" 2>"$W/err"; rc=$?
if [ $rc = 0 ] && grep -qx 'variant=oldwalks' "$W/rec1/image-variant.txt" &&
	grep -qx 'CONFIG_YAKOGL_MALI_SHADER_NIR=n' "$W/rec1/image-variant.txt"; then
	ok "--run of the old walks' images: image-variant.txt says variant=oldwalks, CONFIG_YAKOGL_MALI_SHADER_NIR=n"
else bad "--run old walks record: rc $rc: $(cat "$W/o" "$W/err")"; fi
runrec "$W/def1" "$W/rec0" >"$W/o" 2>"$W/err"; rc=$?
[ $rc = 0 ] && grep -qx 'variant=' "$W/rec0/image-variant.txt" && grep -qx 'CONFIG_YAKOGL_MALI_SHADER_NIR=y' "$W/rec0/image-variant.txt" &&
	ok "--run of the default images: variant= and =y" || bad "--run default record: rc $rc: $(cat "$W/err")"
runrec "$W/def1" "$W/rec1" >"$W/o" 2>"$W/err"; rc=$?
[ $rc = 2 ] && grep -q "use a fresh <out-dir>" "$W/err" && grep -qx 'variant=oldwalks' "$W/rec1/image-variant.txt" &&
	ok "--run of the default images into a record of the old walks' ones: exit 2, the record kept" || bad "--run mixed record: rc $rc: $(cat "$W/err")"
mkdir -p "$W/recs" && printf 'variant=snir\nCONFIG_YAKOGL_MALI_SHADER_NIR=y\n' > "$W/recs/image-variant.txt"
runrec "$W/def1" "$W/recs" >"$W/o" 2>"$W/err"; rc=$?
[ $rc = 2 ] && grep -q "use a fresh <out-dir>" "$W/err" && grep -qx 'variant=snir' "$W/recs/image-variant.txt" &&
	ok "--run into a record of the opt-in shader NIR image (variant=snir): exit 2, the record kept" || bad "--run into snir record: rc $rc: $(cat "$W/err")"
unset T6_DEQP_BUILDER
# the real builder's side of the switch: its dry run carries the conf on a
# Mali board and refuses it on another; the conf turns off a symbol Kconfig
# turns on by default
DQ=$HERE/deqp-tree-images.sh
out=$(MALI_SHADER_NIR=0 env -u ZEPHYR_WS -u DEQP_WORK "$DQ" nanopc_t6 --dry-run "$W/fake.txt" "$W/nir4" A1 2>&1); rc=$?
[ $rc = 0 ] && [ "$out" = 'A1 dEQP-GLES2.a.* [-DEXTRA_CONF_FILE=old-walks.conf]' ] &&
	ok "deqp-tree-images.sh nanopc_t6 with MALI_SHADER_NIR=0: -DEXTRA_CONF_FILE=old-walks.conf" || bad "builder old walks dry run: rc $rc: $out"
out1=$(MALI_SHADER_NIR=1 env -u ZEPHYR_WS -u DEQP_WORK "$DQ" nanopc_t6 --dry-run "$W/fake.txt" "$W/nir4" A1 2>&1); rc=$?
out=$(env -u MALI_SHADER_NIR -u ZEPHYR_WS -u DEQP_WORK "$DQ" nanopc_t6 --dry-run "$W/fake.txt" "$W/nir4" A1 2>&1)
[ $rc = 0 ] && [ "$out1" = "$out" ] && [ "$out" = 'A1 dEQP-GLES2.a.*' ] &&
	ok "deqp-tree-images.sh nanopc_t6: MALI_SHADER_NIR=1 and unset are the same default image, no conf" || bad "builder default dry run: rc $rc: $out1 / $out"
MALI_SHADER_NIR=0 "$DQ" rpi_4b --dry-run "$W/fake.txt" "$W/nir4" >"$W/o" 2>"$W/err"; rc=$?
[ $rc = 2 ] && grep -q "for the Mali boards" "$W/err" && ok "deqp-tree-images.sh: MALI_SHADER_NIR=0 on a V3D board is refused" ||
	bad "builder old walks on rpi_4b: rc $rc: $(cat "$W/err")"
OW=$HERE/../../driver/samples/zephyr/deqp/old-walks.conf
KC=$HERE/../../zephyr/Kconfig
if grep -qx 'CONFIG_YAKOGL_MALI_SHADER_NIR=n' "$OW" &&
	[ "$(awk '/^config /{on = ($2 == "YAKOGL_MALI_SHADER_NIR")} on && $1 == "default" {print $2; exit}' "$KC")" = y ] &&
	! grep -rq 'MALI_SHADER_NIR' "$CONF" "$HERE/../../driver/samples/zephyr/deqp/prj.conf"; then
	ok "old-walks.conf turns the Kconfig symbol off, which defaults to y; neither prj.conf nor nanopc_t6.conf names it (opt-in)"
else bad "old-walks.conf / defaults"; fi
out=$(MALI_SHADER_NIR=0 "$S" --plan "$T" "$W/nir5" "$first" 2>"$W/err"); rc=$?
[ $rc = 0 ] && grep -q "cmake .*-B $W/nir5/base .*-DEXTRA_CONF_FILE=old-walks.conf" <<<"$out" && [ ! -e "$W/nir5" ] &&
	ok "--plan with MALI_SHADER_NIR=0: the image's cmake line carries old-walks.conf" || bad "old walks plan: rc $rc: $out $(cat "$W/err")"
out=$(env -u MALI_SHADER_NIR "$S" --plan "$T" "$W/nir5" "$first" 2>"$W/err"); rc=$?
[ $rc = 0 ] && grep -q "cmake .*-B $W/nir5/base " <<<"$out" && ! grep -q 'old-walks' <<<"$out" &&
	ok "--plan of the default image: no conf on its cmake line" || bad "default plan: rc $rc: $out $(cat "$W/err")"

[ $fail = 0 ] && echo "t6-deqp-images-selftest: all ok"
exit $fail
