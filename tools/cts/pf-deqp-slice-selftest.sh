#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/pf-deqp-slice-selftest.sh
#
# Host-only check of tools/cts/pf-deqp-slice.py on a synthetic pf_deqp run made
# here (no board data): two dEQP children, with a Pass, a refused compile, a
# NotSupported, a JobTimeout, a Fault and two Lost cases, a dmesg with the
# children's markers and private-looking values in it. The slice it writes must
# read in every reader of slices (slices.py check and state,
# mali-deqp-tally.py, mali-slice-readme.py, mali-rerun-tree.py,
# mali-family-tree.py, mali-fail-triage.py) and hold none of those values. The
# same run of dEQP-GLES3 makes a slice of that set.
# Wrong inputs (no results, another header, an unknown status, a dirty or mock
# build, a commit not on main, no date, an existing slice) write nothing. fetch
# runs over a fake ssh. Exit 0 when every check line ran and held.
# gate-row: row: tools   pf-deqp-slice-selftest.sh (the Orange Pi Zero 2W dEQP slice, synthetic runs)
# gate-row: run: selftest_row tools/cts/pf-deqp-slice-selftest.sh
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
checks_sites ok same refused
TOOL=$HERE/pf-deqp-slice.py
fail=0
pass() { printf '  ok    %s\n' "$1"; }
flunk() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
# ok NAME CMD...: CMD succeeds
ok() { checks_ran; local n=$1; shift; if "$@" > "$work/last.out" 2>&1; then pass "$n"; else flunk "$n: $(tail -5 "$work/last.out")"; fi; }
# same NAME WANT GOT
same() { checks_ran; if [ "$2" = "$3" ]; then pass "$1"; else flunk "$1: want '$2', got '$3'"; fi; }
# refused NAME WORD ARGS...: slice exits 1, says WORD and writes nothing
refused() {
	checks_ran
	local n=$1 word=$2; shift 2
	rm -rf "$work/no"
	local rc=0
	python3 -I "$TOOL" slice --out "$work/no/2026-12-26-zero2w-gles2-$sha8" "$@" > "$work/last.out" 2>&1 || rc=$?
	if [ "$rc" = 1 ] && grep -qF -- "$word" "$work/last.out" && [ ! -e "$work/no" ]; then pass "$n"
	else flunk "$n: rc=$rc $(tail -3 "$work/last.out")"; fi
}

work=$(mktemp -d "${TMPDIR:-/tmp}/pf-deqp-slice.XXXXXX") || exit 1
trap 'rm -rf "$work"' EXIT
unset YAKOGL_REDACTION_PRIVATE YAKOGL_REDACTION_PRIVATE_FILE REDACT_EXTRA
# put together here, so no line of this file holds what a redaction scan finds
at=@
homes=/home
export BOARD_HOST=root${at}fakeboard-zz MAIN_REF=HEAD

commit=$(git -C "$HERE" rev-parse HEAD) || exit 1
sha8=${commit:0:8}
build=v0.1.0-1-g${commit:0:10}

# --- the synthetic raw run ----------------------------------------------------
raw=$work/raw
mkdir -p "$raw/full.tsv.d"
g=dEQP-GLES2.functional.selftest
tab=$(printf '\t')
{
	printf 'case\tstatus\tdetail\tdraws_refused\tshaders_refused\twork_lost\tjob_faults\trefusal\tseconds\n'
	printf '%s.a_pass\tPass\tPass\t0\t0\t0\t0\t-\t0.50\n' $g
	printf '%s.b_refused\tFail\tShader compile failed\t0\t1\t0\t0\tcompile: texture2DLod is not lowered yet\t0.10\n' $g
	printf '%s.c_nosupport\tNotSupported\tno extension at %s/someone/deqp.cpp\t0\t0\t0\t0\t-\t0.00\n' $g $homes
	printf '%s.d_jobtimeout\tJobTimeout\tstopped jobs 2 (never ended), and finished later work; dEQP Pass: Pass\t0\t0\t0\t2\t-\t30.00\n' $g
	printf '%s.e_crash\tLost\tchunk-crash: the child ended inside the case (signal: 11)\t0\t0\t0\t0\t-\t0.00\n' $g
	printf '%s.f_fault\tFault\twork lost 0, faulted jobs 1; dEQP Pass: Pass\t0\t0\t0\t1\t-\t1.00\n' $g
	printf '%s.g_notrun\tLost\tnot-run: dEQP ended without beginning it\t0\t0\t0\t0\t-\t0.00\n' $g
} > "$raw/full.tsv"
cat > "$raw/full.out" <<EOF
pf_deqp: build $build
pf_deqp: 7 case(s) selected, 0 with a line already, 7 to run; batches of 5, timeout 120 s a case
pf_deqp: child p0: 5 case(s) from $g.a_pass
pf_deqp: $g.a_pass Pass Pass
pf_deqp: $g.b_refused Fail Shader compile failed
pf_deqp: $g.c_nosupport NotSupported no extension
pf_deqp: $g.d_jobtimeout JobTimeout stopped jobs 2
pf_deqp: $g.e_crash Lost chunk-crash: the child ended inside the case (signal: 11)
pf_deqp: child p1: 2 case(s) from $g.f_fault
pf_deqp: $g.f_fault Fault work lost 0
pf_deqp: $g.g_notrun Lost not-run: dEQP ended without beginning it
EOF
printf 'pf_deqp: case-start %s.f_fault\n' $g > "$raw/full.tsv.d/p1.log"
cat > "$raw/full.tsv.run" <<EOF
build=$build
boot_id=00000000-0000-0000-0000-000000000001
kernel=6.18.0-selftest
gpu=panfrost 1.4.0, gpu_id 0x70930000, tiler_features 0x209
EOF
cat > "$raw/dmesg.txt" <<EOF
[    1.000000] Kernel command line: root=UUID=selftest
[    9.000000] yakogl-run-start pf_deqp p0 $g.a_pass
[    9.100000] smoke of an earlier run
[    9.200000] yakogl-run-end pf_deqp p0
[   10.000000] yakogl-run-start pf_deqp p0 $g.a_pass
[   11.000000] panfrost 1800000.gpu: gpu sched timeout, js=1, status=0x8
[   11.100000] wlan0: fakeboard-zz link 192.0.2.77 from aa:bb:cc:dd:ee:ff
[   12.000000] yakogl-run-end pf_deqp p0
[   12.000000] yakogl-run-start pf_deqp p10 $g.zz
[   13.000000] yakogl-run-end pf_deqp p10
EOF
printf 'fetched=2026-12-26T01:02:03Z\nredact=fakehostname-zz\n' > "$raw/fetch.txt"

# --- the slice ----------------------------------------------------------------
log=$work/log
s=$log/2026-12-26-zero2w-gles2-$sha8
ok "slice writes" python3 -I "$TOOL" slice "$raw" --out "$s"
same "cases.tsv: statuses as slices.py reads them" \
	"a_pass=Pass b_refused=Fail c_nosupport=NotSupported d_jobtimeout=Timeout e_crash=NoResult f_fault=Crash g_notrun=NoResult" \
	"$(tail -n +5 "$s/cases.tsv" | cut -f1,2 | sed "s/^$g\.//; s/$tab/=/" | paste -sd' ')"
same "results.tsv keeps pf_deqp's words" "Pass Fail NotSupported JobTimeout Lost Fault Lost" \
	"$(tail -n +2 "$s/results.tsv" | cut -f2 | paste -sd' ')"
same "refusals.tsv" "$g.b_refused${tab}compile: texture2DLod is not lowered yet" "$(tail -n +2 "$s/refusals.tsv")"
same "chunks.tsv" "1 p0 5 crash 31 2 1 - - -|2 p1 2 fault 1 - - - - -" \
	"$(tail -n +2 "$s/chunks.tsv" | tr '\t' ' ' | paste -sd'|')"
same "kmsg: the last p0 run's lines" "2" "$(grep -c . "$s/kmsg/p0.txt")"
same "meta" "commit=$commit board=orangepi-zero2w kernel=6.18.0-selftest driver=panfrost 1.4.0 fetched=2026-12-26T01:02:03Z" \
	"$(grep -E '^(commit|board|kernel|driver|fetched)=' "$s/meta.txt" | awk -F= '{v[$1] = $0} END {print v["commit"], v["board"], v["kernel"], v["driver"], v["fetched"]}')"
ok "slice.txt: board, date" grep -qx 'date=2026-12-26' "$s/slice.txt"
same "a Lost case's detail is the reason alone" "chunk-crash not-run" \
	"$(awk -F'\t' '$2 == "Lost" {print $3}' "$s/results.tsv" | paste -sd' ')"
ok "nothing private stays" bash -c '! grep -rqE "fakeboard-zz|fakehostname|192\.0\.2\.77|aa:bb:cc|/someone/" "$1"' _ "$s"
ok "slices.py check" python3 -I "$HERE/slices.py" check "$s"
ok "slices.py state" bash -c 'python3 -I "$1/slices.py" state --log "$2" --board zero2w | grep -q "zero2w gles2: 7 cases"' _ "$HERE" "$log"
tail -n +2 "$s/results.tsv" | cut -f1 > "$work/mustpass.txt"
ok "mali-deqp-tally.py covers it" python3 -I "$HERE/mali-deqp-tally.py" --check-cover --no-git "$work/mustpass.txt" "$s"
ok "mali-deqp-tally.py tallies it" bash -c 'python3 -I "$1/mali-deqp-tally.py" --tally "$2" | grep -q "^JobTimeout"' _ "$HERE" "$s"
ok "mali-slice-readme.py" python3 -I "$HERE/mali-slice-readme.py" --check "$s"
ok "mali-rerun-tree.py: the Lost cases" bash -c 'python3 -I "$1/mali-rerun-tree.py" --mustpass "$2" --prefix Z2RR "$3" | grep -q e_crash' _ "$HERE" "$work/mustpass.txt" "$s"
ok "mali-family-tree.py" python3 -I "$HERE/mali-family-tree.py" --mustpass "$work/mustpass.txt" "$s"
ok "mali-fail-triage.py" bash -c 'python3 -I "$1/mali-fail-triage.py" "$2" | grep -q "DLod is not lowered"' _ "$HERE" "$s"
ok "the .license sidecars" test -f "$s/meta.txt.license" -a -f "$s/kmsg/p0.txt.license"

# --- the other module ---------------------------------------------------------
g3=${g/GLES2/GLES3}
raw3=$work/raw3
cp -r "$raw" "$raw3"
sed -i "s/$g/$g3/" "$raw3/full.tsv" "$raw3/full.out" "$raw3/dmesg.txt" "$raw3/full.tsv.d/p1.log"
echo module=gles3 >> "$raw3/full.tsv.run"
log3=$work/log3
s3=$log3/2026-12-26-zero2w-gles3-$sha8
ok "gles3: slice writes" python3 -I "$TOOL" slice "$raw3" --out "$s3"
same "gles3: set" "set=gles3" "$(grep '^set=' "$s3/slice.txt")"
same "gles3: tree and library" "tree=tools/cts/gles3-mustpass.txt lib=pf_deqp $build,features=none" \
	"$(grep -E '^(tree|lib)=' "$s3/meta.txt" | paste -sd' ')"
same "gles2: tree and library" "tree=tools/cts/gles2-mustpass.txt lib=pf_deqp $build,features=report-es2" \
	"$(grep -E '^(tree|lib)=' "$s/meta.txt" | paste -sd' ')"
same "gles3: every case is there" 7 "$(tail -n +2 "$s3/results.tsv" | grep -c "^$g3\.")"
ok "gles3: README and sidecars name the suite" bash -c 'grep -q "^# .* dEQP-GLES3 " "$1/README.md" && grep -q "dEQP-GLES3 run" "$1/meta.txt.license" && ! grep -rq GLES2 "$1"' _ "$s3"
ok "gles3: slices.py check" python3 -I "$HERE/slices.py" check "$s3"
ok "gles3: slices.py state" bash -c 'python3 -I "$1/slices.py" state --log "$2" --board zero2w | grep -q "zero2w gles3: 7 cases"' _ "$HERE" "$log3"
tail -n +2 "$s3/results.tsv" | cut -f1 > "$work/mustpass3.txt"
ok "gles3: mali-deqp-tally.py covers it" python3 -I "$HERE/mali-deqp-tally.py" --check-cover --no-git "$work/mustpass3.txt" "$s3"
ok "gles3: mali-slice-readme.py" python3 -I "$HERE/mali-slice-readme.py" --check "$s3"
ok "gles3: mali-rerun-tree.py: the Lost cases" bash -c 'python3 -I "$1/mali-rerun-tree.py" --mustpass "$2" --prefix Z2RR "$3" | grep -q e_crash' _ "$HERE" "$work/mustpass3.txt" "$s3"

# the header is pf_deqp.rs's: one place says it
same "COLUMNS is pf_deqp.rs's HEADER" \
	"$(sed -n 's/^const HEADER: &str = "\(.*\)";$/\1/p' "$HERE/../mali/panfrost/src/bin/pf_deqp.rs" | sed 's/\\t/ /g')" \
	"$(python3 -I -c 'import runpy,sys; print(" ".join(runpy.run_path(sys.argv[1])["COLUMNS"]))' "$TOOL")"

# --- wrong inputs ---------------------------------------------------------------
again() { rm -rf "$work/w"; cp -r "$raw" "$work/w"; }
refused "no such directory" "not a directory" "$work/none"
refused "no results" "no results file" "$raw" --name none
again; sed -i '1s/.*/case\tstatus\tdetail/' "$work/w/full.tsv"
refused "another header" "header" "$work/w"
again; sed -i 's/\tNotSupported\t/\tMaybe\t/' "$work/w/full.tsv"
refused "an unknown status" "status 'Maybe'" "$work/w"
again; printf '%s.h\tPa\n' $g >> "$work/w/full.tsv"
refused "a torn line" "not a result line" "$work/w"
again; sed -i "s/^build=.*/build=$build-dirty/" "$work/w/full.tsv.run"
refused "a dirty build" "not a commit" "$work/w"
again; echo module=gles3 >> "$work/w/full.tsv.run"
refused "another module in the run's record" "module=gles3" "$work/w"
again; sed -i "s/^$g\.b/$g3.b/" "$work/w/full.tsv"
refused "cases of two modules" "a slice is of one of" "$work/w"
again; sed -i "s/^dEQP-GLES2/dEQP-GLES31/" "$work/w/full.tsv"
refused "a module pf_deqp has not" "a slice is of one of" "$work/w"
again; echo mock=1 >> "$work/w/full.tsv.run"
refused "a mock run" "--mock" "$work/w"
again; rm "$work/w/fetch.txt"
refused "no date" "no fetch.txt" "$work/w"
again; rm "$work/w/full.out"
refused "no stdout" "no stdout file" "$work/w"
offmain=refs/heads/no-such-branch-zz
export MAIN_REF=$offmain
refused "a commit not on main" "is not on" "$raw"
export MAIN_REF=HEAD
rm -rf "$work/w"
ok "an existing slice is not overwritten" bash -c '! python3 -I "$1" slice "$2" --out "$3" && test -f "$3/cases.tsv"' _ "$TOOL" "$raw" "$s"

# --- fetch over a fake ssh ------------------------------------------------------
mkdir -p "$work/bin" "$work/board"
cp -r "$raw/full.tsv" "$raw/full.out" "$raw/full.tsv.d" "$raw/full.tsv.run" "$work/board/"
printf '#!/bin/sh\nshift\nPATH="%s:$PATH" exec sh -c "$1"\n' "$work/bin" > "$work/bin/ssh"
printf '#!/bin/sh\ncat "%s"\n' "$raw/dmesg.txt" > "$work/bin/dmesg"
printf '#!/bin/sh\necho fakehostname-zz\n' > "$work/bin/hostname"
chmod +x "$work/bin"/*
ok "fetch" env SSH="$work/bin/ssh" python3 -I "$TOOL" fetch --out "$work/fetched" --dir "$work/board"
ok "fetch brought the files and the clock" bash -c 'cd "$1" && test -f full.tsv -a -f full.out -a -f full.tsv.run -a -f full.tsv.d/p1.log -a -f dmesg.txt && grep -q "^fetched=20" fetch.txt' _ "$work/fetched"
ok "a fetched run slices" python3 -I "$TOOL" slice "$work/fetched" --out "$work/two/$(date -u +%Y-%m-%d)-zero2w-gles2-$sha8"
ok "fetch without BOARD_HOST is refused" bash -c '! env -u BOARD_HOST python3 -I "$1" fetch --out "$2"' _ "$TOOL" "$work/nohost"

checks_end || fail=$((fail + 1))
[ "$fail" = 0 ] && echo "pf-deqp-slice-selftest: all passed" || echo "pf-deqp-slice-selftest: $fail FAILED"
[ "$fail" = 0 ]
