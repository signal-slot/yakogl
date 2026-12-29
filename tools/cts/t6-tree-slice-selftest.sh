#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# Self-test of tools/cts/t6-tree-slice.py on synthetic run directories
# (tools/cts/testdata/t6-tree-slice/): a clean row, a reset row, a console-lost
# row whose rerun is a second directory, a row whose console carries board
# addresses, a serial number, a UUID and a node@addr (written into a copy here, never into the tree), and a noboot row;
# the image variant the runner records (image-variant.txt) and its refusal when records of two variants mix.
# Host only; no board, no pinned count.
# gate-row: row: tools   t6-tree-slice-selftest.sh (t6-tree-slice.py writes a checked t6-gles2 slice from the tree's console records)
# gate-row: run: no_board_env bash tools/cts/t6-tree-slice-selftest.sh
set -u
here=$(cd "$(dirname "$0")" && pwd)
tool="$here/t6-tree-slice.py"
t=$(mktemp -d "${TMPDIR:-/tmp}/t6-tree-slice.XXXXXX")
trap 'rm -rf "$t"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
cp -r "$here/testdata/t6-tree-slice" "$t/fx"
# the board addresses are put together here so no address literal is in the tree
a1="192.168.$((70 + 7)).5"; a2="10.$((70 + 7)).8.9"
sed -i "s/@ADDR@/$a1/; s/@ADDR2@/$a2/" "$t"/fx/records/*R04*/console.txt
# a console with a serial number, a UUID and a node@addr, built here for the same reason
sn="XY$((70 + 7))Z0$((70 + 7))"; uu="1234abcd-12ab-34cd-56ef-0123456789ab"; nd="serial@$((70 + 7))00a000"
sed -i "s/@SERIAL@/$sn/; s/@UUID@/$uu/; s/@NODE@/$nd/" "$t"/fx/records/*R06*/console.txt
C=0123456789abcdef0123456789abcdef01234567
out="$t/2026-12-10-t6-gles2-S1x-${C:0:8}"
run() { python3 -I "$tool" --part S1x --commit "$C" --date 2026-12-10 --out "$out" "$@"; }

python3 -I "$tool" --help >/dev/null && ok "--help" || bad "--help"
run "$t/fx/records" "$t/fx/rerun" >"$t/o" 2>"$t/e"; rc=$?
[ "$rc" = 1 ] && ok "a noboot row makes exit 1" || bad "exit code $rc"
grep -q 'T6S1R05: no usable capture' "$t/e" && ok "the noboot row is named on stderr" || bad "noboot not named"
[ ! -e "$out/T6S1R05.console.txt" ] && ok "no file for the unusable row" || bad "file for noboot row"
for l in T6S1R01 T6S1R02 T6S1R03 T6S1R04 T6S1R06; do [ -f "$out/$l.console.txt" ] && ok "$l written" || bad "$l missing"; done
grep -q 'T6S1R03 <- .*1100-T6S1R03.*(done' "$t/o" && ok "the rerun's done capture wins over console-lost" || bad "rerun not chosen"
grep -q 'dEQP-GLES2.functional.c.two' "$out/cases.tsv" && ok "rerun's case in cases.tsv" || bad "rerun case missing"
grep -q $'functional.b.two\tCrash' "$out/cases.tsv" && ok "reset row's Crash kept" || bad "Crash lost"
grep -q 'a.three' "$out/cases.tsv" && grep -q $'a.two\tFail' "$out/cases.tsv" && ok "Fail and NotSupported read" || bad "statuses"
grep -q '^scope=rows T6S1R01 T6S1R02 T6S1R03 T6S1R04 T6S1R06 of the T6 gles2 tree, Zephyr images (kexec)$' "$out/slice.txt" && ok "slice.txt scope" || bad "scope"
grep -q '^board=t6$' "$out/slice.txt" && grep -q '^set=gles2$' "$out/slice.txt" && grep -q '^result=cases$' "$out/slice.txt" && ok "slice.txt keys" || bad "keys"
grep -rqF -e "$a1" -e "$a2" "$out" && bad "an address survived" || ok "addresses redacted"
grep -rqF -e "$sn" -e "$uu" -e "$nd" "$out" && bad "a serial, UUID or node@addr survived" || ok "serial, UUID and node@addr redacted"
grep -q 'SerialNumber <redacted>' "$out/T6S1R06.console.txt" && grep -q '<uuid>' "$out/T6S1R06.console.txt" && grep -q '<userhost>' "$out/T6S1R06.console.txt" \
	&& ok "placeholders in place" || bad "placeholders missing"
python3 -I "$here/mali-slice-redact.py" "$out" >/dev/null && ok "mali-slice-redact.py passes" || bad "mali-slice-redact.py"
python3 -I "$here/slices.py" check "$out" >/dev/null && ok "slices.py check passes" || bad "slices.py check"
printf '%s\n' dEQP-GLES2.functional.d.one dEQP-GLES2.functional.e.one > "$t/mp.txt"
mkdir "$t/log"; cp -r "$out" "$t/log/"
python3 -I "$here/slices.py" state --log "$t/log" --board t6 --set gles2 --mustpass "$t/mp.txt" --cases Unnamed | grep -q 'functional.e.one' \
	&& ok "the unusable row's case is Unnamed" || bad "Unnamed"
# all rows usable: exit 0
rm -rf "$out"; rm -rf "$t"/fx/records/*R05*
run "$t/fx/records" "$t/fx/rerun" >/dev/null 2>&1 && ok "exit 0 when every row is usable" || bad "exit 0 case"
# --rows naming a row with no capture
rm -rf "$out"
run --rows T6S1R01,T6S1R09 "$t/fx/records" >/dev/null 2>"$t/e"; [ $? = 1 ] && grep -q 'T6S1R09: no usable capture' "$t/e" && ok "--rows names a missing row" || bad "--rows"
# which image ran (t6-deqp-images.sh --run's image-variant.txt): the default
# one (the shader NIR path) gives no variant=; the old walks' image gives
# variant=oldwalks; a historical record of the opt-in shader NIR image still
# gives variant=snir; records of two kinds are refused
rm -rf "$out"
run "$t/fx/records" "$t/fx/rerun" >/dev/null 2>&1
! grep -q '^variant=' "$out/slice.txt" && ok "records without image-variant.txt: no variant= (the default image)" || bad "default variant"
rm -rf "$out"
printf '# selftest\nvariant=\nCONFIG_YAKOGL_MALI_SHADER_NIR=y\n' > "$t/fx/records/image-variant.txt"
cp "$t/fx/records/image-variant.txt" "$t/fx/rerun/"
run "$t/fx/records" "$t/fx/rerun" >/dev/null 2>&1
! grep -q '^variant=' "$out/slice.txt" && ! grep -q 'CONFIG_YAKOGL_MALI_SHADER_NIR' "$out/slice.txt" &&
	ok "records of the default image (variant=, =y): no variant=, the scope unchanged" || bad "default image record"
printf '# selftest\nvariant=oldwalks\nCONFIG_YAKOGL_MALI_SHADER_NIR=n\n' > "$t/fx/records/image-variant.txt"
cp "$t/fx/records/image-variant.txt" "$t/fx/rerun/"
oout="$out-oldwalks"
python3 -I "$tool" --part S1x --commit "$C" --date 2026-12-10 --out "$oout" "$t/fx/records" "$t/fx/rerun" >/dev/null 2>"$t/e"; rc=$?
[ "$rc" = 0 ] && grep -qx 'variant=oldwalks' "$oout/slice.txt" && grep -q 'CONFIG_YAKOGL_MALI_SHADER_NIR=n (the old walks alone)$' "$oout/slice.txt" \
	&& python3 -I "$here/slices.py" check "$oout" >/dev/null && ok "the old walks' image's records: variant=oldwalks, the scope says so, slices.py check passes" \
	|| bad "oldwalks variant: rc $rc: $(cat "$t/e")"
printf '# selftest\nvariant=snir\nCONFIG_YAKOGL_MALI_SHADER_NIR=y\n' > "$t/fx/records/image-variant.txt"
cp "$t/fx/records/image-variant.txt" "$t/fx/rerun/"
nout="$out-snir"
python3 -I "$tool" --part S1x --commit "$C" --date 2026-12-10 --out "$nout" "$t/fx/records" "$t/fx/rerun" >/dev/null 2>"$t/e"; rc=$?
[ "$rc" = 0 ] && grep -qx 'variant=snir' "$nout/slice.txt" && grep -q 'CONFIG_YAKOGL_MALI_SHADER_NIR=y$' "$nout/slice.txt" \
	&& python3 -I "$here/slices.py" check "$nout" >/dev/null && ok "a historical record of the opt-in shader NIR image: variant=snir, the scope says so, slices.py check passes" \
	|| bad "snir variant: rc $rc: $(cat "$t/e")"
printf '# selftest\nvariant=\nCONFIG_YAKOGL_MALI_SHADER_NIR=y\n' > "$t/fx/rerun/image-variant.txt"
rm -rf "$nout"
python3 -I "$tool" --part S1x --commit "$C" --date 2026-12-10 --out "$nout" "$t/fx/records" "$t/fx/rerun" >/dev/null 2>"$t/e"; rc=$?
[ "$rc" = 2 ] && grep -q 'different images' "$t/e" && [ ! -e "$nout" ] && ok "records of two image variants (snir and the default): exit 2, no slice" \
	|| bad "mixed variants: rc $rc: $(cat "$t/e")"
printf '# selftest\nvariant=oldwalks\nCONFIG_YAKOGL_MALI_SHADER_NIR=n\n' > "$t/fx/records/image-variant.txt"
rm -rf "$oout"
python3 -I "$tool" --part S1x --commit "$C" --date 2026-12-10 --out "$oout" "$t/fx/records" "$t/fx/rerun" >/dev/null 2>"$t/e"; rc=$?
[ "$rc" = 2 ] && grep -q 'different images' "$t/e" && [ ! -e "$oout" ] && ok "records of two image variants (oldwalks and the default): exit 2, no slice" \
	|| bad "mixed oldwalks: rc $rc: $(cat "$t/e")"
[ "$fail" = 0 ] && echo ok || echo "t6-tree-slice-selftest: FAILED"
exit "$fail"
