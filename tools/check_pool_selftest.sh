#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The row pool (--jobs): the same log with one job and four, and a lane
# that orders a writer before its reader.
# gate-row: row: tools   check.sh --jobs: the log in order, the counts, a lane
# gate-row: run: tools/check_pool_selftest.sh
# gate-row: scope: local
#
# Pins tools/check.sh's row pool (--jobs). The same rows give the same log,
# line for line, with one job and with four: the order is the script's, a
# warning and a failure are red, a gap is counted and is not a pass. And a
# row that reads what an earlier row writes (`uses w:NAME` / `r:NAME`) waits
# for it; the control without the `uses` lines shows the reader fails when
# it does not wait, so the pass above is the lane's. And the compiler slots
# bound the compilers at once, never the rows (issue #25313): with one slot
# two compilers that would overlap do not, while two rows that run no
# compiler still do, and the control with many slots shows the probe sees
# two compilers at once when there are. With a real cargo: rows of two
# feature sets build at the same time (a target directory each), a row that
# waits for cargo's lock holds no slot (another set compiles meanwhile, with
# one slot), the units of the compilers at once never exceed the slots' and a
# test crate takes one unit, and the times table names each row's target
# directory. And the jobserver's own failure: its FIFO is not
# under the checkout (a `git clean` of the next job removed it from under an
# orphaned gate, whose cargo then stored rustc's "failed to connect to
# jobserver" in the shared target directory, where every later build of the
# unit replays it), and a diagnostic of that kind that cargo stored earlier is
# removed before the rows run -- tested on the file a real cargo wrote, and the
# live case stays red (a probe whose jobserver cannot be opened). And a
# self-test row whose self-test exits 77 is a gap, not a failure. And
# --until: the rows after it are left out, never a pass (exit 3). And
# --stop-at-failure: no row starts once a row has failed.
set -u
# grep, sort and the tools the rows call print localized messages: compare C.
export LC_ALL=C LANG=C LANGUAGE=C
cd "$(dirname "$0")/.." || exit 2
fails=0
checks=0
mkdir -p build/check
dir=$(mktemp -d build/check/pool-selftest.XXXXXX) || exit 2
trap 'rm -rf "$dir"' EXIT
expect() {
  local label=$1 pattern=$2 out=$3
  checks=$((checks + 1))
  grep -qE "$pattern" <<<"$out" || {
    echo "FAIL $label: no line matches '$pattern'"
    printf '%s\n' "$out" | sed 's/^/    /' | tail -15
    fails=$((fails + 1))
  }
}
# A demo run's compilers have room for many at once unless the caller says
# otherwise: until issue #25313 check.sh took a slot per row, so on a host
# with little free memory (runner C: 6 GB available = 1 slot of 3072 MB) the
# rows ran one at a time, and the lane control below could not tell the lane
# from the slots (CI run 39100532612).
#
# Each demo run is an outermost check.sh (no jobserver in its environment),
# so it looks through its target directory for stored jobserver diagnostics
# and edits the files that hold one (tools/gate/pool.sh,
# purge_cached_jobserver_warnings). Its target directory is an empty one of
# this self-test's: with the caller's, the gate's own, every demo run walked
# the whole build of the gate beside the rows that write it, and could edit
# a file a sibling row's cargo was writing. On a runner short of disk time
# the walk took minutes: the row ran 619 to 1299 s instead of 105 to 170 s
# with little CPU time, and the nested run below was cut at its 120 s (10
# of 558 pull-request gates, 2026-12-19 to 12-22).
demo_target=$PWD/$dir/no-target
mkdir -p "$demo_target"
demo() {
  rm -f "$dir/lane" "$dir"/slot.*
  YAKOGL_CHECK_MEM_BUDGET_MB=${YAKOGL_CHECK_MEM_BUDGET_MB-999999} CARGO_TARGET_DIR=$demo_target \
  env -u YAKOGL_CHECK_JOBS -u MAKEFLAGS -u CARGO_MAKEFLAGS tools/check.sh --jobs "$1" --pool-demo "$dir" ${2-} 2>&1 |
    sed -u 's/\x1b\[[0-9;]*m//g'
}
# The log without the times, which differ between runs.
untimed() { printf '%s\n' "$1" | sed -E 's/ \[[0-9]+s\]$//; s/ in [0-9]+s;/;/; /^check.sh: compilers book/d; /^check.sh: compiler slots and lock waits/d; /^      time  \+/d'; }
one=$(demo 1)
four=$(demo 4)
for jobs in 1 4; do
  out=$one
  [ "$jobs" = 4 ] && out=$four
  expect "jobs $jobs: the counts" '^check.sh: 7 ok, 2 failed, 1 gap\(s\)' "$out"
  expect "jobs $jobs: a row's times under its line" '^      time  \+[0-9.]+s\.\.\+[0-9.]+s: waited [0-9.]+s for a place in the pool, [0-9.]+s for earlier rows' "$out"
  expect "jobs $jobs: a warning is red" '^FAIL  demo    warns: 1 warning\(s\)' "$out"
  expect "jobs $jobs: a failure is red, its output under it" '^demo output$' "$out"
  expect "jobs $jobs: the reader waited for the writer" '^ok    demo    reads the lane.s file' "$out"
  expect "jobs $jobs: the gate is red" '^check.sh: fix the above' "$out"
done
checks=$((checks + 1))
if [ "$(untimed "$one" | grep -v whole.output)" != "$(untimed "$four" | grep -v whole.output)" ]; then
  echo "FAIL the log with four jobs is not the log with one:"
  diff <(untimed "$one") <(untimed "$four") | head -20
  fails=$((fails + 1))
fi
out=$(demo 4 nolanes)
expect "control: without the lane, the reader does not wait" '^FAIL  demo    reads the lane.s file' "$out"
out=$(YAKOGL_DEMO_AT_ONCE=1 YAKOGL_CHECK_MEM_BUDGET_MB=1 demo 4)
expect "one slot: the budget line" '^check.sh: compilers book at most 1 MB' "$out"
expect "one slot: compiler a ran alone" '^ok    demo    compiler a' "$out"
expect "one slot: compiler b ran alone" '^ok    demo    compiler b' "$out"
expect "one slot: a compiler's row says it compiled" '^      time  .*; 1 compiler\(s\): [0-9.]+ compiler-s compiling' "$out"
# Fails on the code before issue #25313, where each row took a slot.
expect "one slot: two rows that run no compiler run at once (a row holds no slot)" '^rows: 2 at once$' "$out"
expect "one slot: every jobserver token is back (the waiting compiler lent its own)" '^check.sh: jobserver: ([0-9]+) of \1 tokens back at the end' "$out"
out=$(YAKOGL_DEMO_AT_ONCE=1 YAKOGL_CHECK_MEM_BUDGET_MB=999999 demo 4)
expect "control: with many slots the probe sees two compilers at once" '^compilers: 2 at once$' "$out"
# A check.sh inside a gate row (as this self-test's are) finds the outer
# run's slots' wrapper in RUSTC_WRAPPER. Set here, so the case does not hang
# on where the self-test runs. Fails on the code before the fix, which kept
# it as the inner wrapper: each compiler took its slot twice, and with one
# slot the second waited for ever for the units the first held (PR #25319's
# gate, run 47630483538: no line for 3 h 56 min, until the job's limit).
# The timeout makes that a failed check, not a hang.
out=$(YAKOGL_DEMO_AT_ONCE=1 YAKOGL_CHECK_MEM_BUDGET_MB=1 RUSTC_WRAPPER="$PWD/tools/check_rustc_slot.py" \
  CARGO_TARGET_DIR=$demo_target timeout 120 env -u YAKOGL_CHECK_JOBS -u MAKEFLAGS -u CARGO_MAKEFLAGS tools/check.sh --jobs 4 --pool-demo "$dir" 2>&1 |
  sed 's/\x1b\[[0-9;]*m//g')
expect "nested: compiler a ran under the outer run's wrapper" '^ok    demo    compiler a' "$out"
expect "nested: compiler b ran under the outer run's wrapper" '^ok    demo    compiler b' "$out"
expect "nested: the run ended" '^check.sh: [0-9]+ ok, [0-9]+ failed' "$out"
# The wrapper itself: started as its own inner wrapper on one slot, it stops
# at once and says why; before the fix it waited for ever.
out=$(mkdir -p "$dir/guard" && YAKOGL_CHECK_SLOTS_DIR="$PWD/$dir/guard" YAKOGL_CHECK_MEM_BUDGET_MB=1 \
  YAKOGL_CHECK_INNER_WRAPPER="$PWD/tools/check_rustc_slot.py" timeout 20 tools/check_rustc_slot.py true --crate-name guard src/lib.rs 2>&1
  echo "exit $?")
expect "guard: a wrapper under itself fails with the reason" 'would wait for its own units for ever' "$out"
expect "guard: it fails, not times out" '^exit 1$' "$out"
# A row with no progress is named while it runs, with its processes: a row
# with no output, against a limit of 2 s. Without the watcher, a row that
# never ended stopped the log with no word of which row (PR #25319's gate).
# The control: the default limit names no row here.
# The row waits for a lock this self-test holds, and the self-test lets it
# go only when the log lists the row's process: the row ends after the
# watcher's line, however slow the host (issue #25438: a row of `sleep 6`
# ended before a loaded watcher listed it). demo's sed writes each line at
# once (-u), so the log is read while the run writes it. The run does not
# inherit the lock's fd, or the lock would stay held after the self-test
# closes it. The wait is bounded only so that a broken watcher fails the
# checks below.
exec 5> "$dir/stall.lock"
flock 5
YAKOGL_CHECK_STALL_S=2 YAKOGL_DEMO_ROW="flock '$dir/stall.lock' true" demo 4 > "$dir/stall.log" 5>&- &
stall=$!
i=0
until grep -q "^      .* flock $dir/stall\.lock true$" "$dir/stall.log" || ! kill -0 "$stall" 2> /dev/null; do
  i=$((i + 1))
  [ "$i" -lt 6000 ] || break
  sleep 0.1
done
exec 5>&-
wait "$stall"
out=$(cat "$dir/stall.log")
expect "stall: the row is named" '^check.sh: no progress for [0-9]+s: row [0-9]+ "demo    extra", running [0-9]+s; its processes:$' "$out"
expect "stall: its processes are listed" "^      .* flock $dir/stall\\.lock true$" "$out"
expect "stall: the row still passes" '^ok    demo    extra' "$out"
checks=$((checks + 1))
if grep -q 'no progress' <<<"$(printf '%s\n' "$one" "$four")"; then
  echo "FAIL control: a row was named with the default limit"
  fails=$((fails + 1))
fi
# The class a compiler books (tools/check_rustc_slot.py): the Mali code
# generator's library and unit-test binary, the shader back ends' unit-test
# binary, the facade (`other`, it is small), a test crate, a build script,
# a registry dependency (cargo caps its lints), another crate; none for a
# probe.
units=$(cd tools && python3 -c '
import check_rustc_slot as m
for a in (["--crate-name", "yakogl_shaderc_mali", "--edition=2021", "src/shaderc/online/mali/lib.rs"],
          ["--crate-name", "yakogl_shaderc_mali", "--test", "src/shaderc/online/mali/lib.rs"],
          ["--crate-name", "yakogl_shaderc", "--test", "src/shaderc/lib.rs"],
          ["--crate-name", "yakogl", "--test", "src/lib.rs"],
          ["--crate-name", "gc_scene", "--test", "tests/gc_scene.rs"],
          ["--crate-name", "build_script_build", "build.rs"],
          ["--crate-name", "libc", "--cap-lints", "allow", "src/lib.rs"],
          ["--crate-name", "yakogl_precompile", "src/main.rs"],
          ["-", "--crate-name", "___", "--print=file-names"],
          ["-vV"]):
    c = m.units_of(a)[3]
    print(c[0] if c else "none", end=" ")
')
checks=$((checks + 1))
want="shaderc-mali shaderc-mali-unit-test shaderc-unit-test other test-crate build-script dependency other none none "
[ "$units" = "$want" ] || { echo "FAIL classes: Mali code generator, its test, shader back ends' test, facade test, test crate, build script, dependency, other, cargo's probe, -vV took '$units', not '$want'"; fails=$((fails + 1)); }
# The units of the classes the cargo demo below meets: its library (named
# yakogl_shaderc_mali, so it takes the code generator's class, which holds
# two test crates), its test crates, its build script.
read -r U_MB U_LIB U_TEST U_BUILD < <(cd tools && python3 -c '
import check_rustc_slot as m
print(m.UNIT_MB, *(-(-m.class_named(c)[5] // m.UNIT_MB) for c in ("shaderc-mali", "test-crate", "build-script")))
')
# A real cargo through the pool (--cargo-demo): a crate with features a, b
# and c whose build script sleeps 8 s under `a`, so a row of `a` holds
# cargo's lock on its target directory while no compiler of it runs, and the
# second row of `a` waits for that lock. An inner RUSTC_WRAPPER (kept by
# check.sh, run by the slots' wrapper) makes each compiler take a second
# longer and logs when it ran and for which row.
abs=$PWD/$dir
crate=$dir/slotcrate
mkdir -p "$crate/src" "$crate/tests"
printf '[package]\nname = "yakogl-shaderc-mali"\nversion = "0.0.0"\nedition = "2021"\n\n[features]\na = []\nb = []\nc = []\n\n[workspace]\n' > "$crate/Cargo.toml"
printf 'fn main() { if std::env::var_os("CARGO_FEATURE_A").is_some() { std::thread::sleep(std::time::Duration::from_secs(8)); } }\n' > "$crate/build.rs"
: > "$crate/src/lib.rs"
for t in t1 t2 t3; do printf '#[test]\nfn %s() {}\n' "$t" > "$crate/tests/$t.rs"; done
cat > "$dir/logwrap.sh" <<'WRAP'
#!/bin/sh
crate='' prev=''
for a in "$@"; do [ "$prev" = --crate-name ] && crate=$a; prev=$a; done
case "$crate" in '' | ___) exec "$@" ;; esac
s=$(date +%s.%N)
sleep 1
"$@"
rc=$?
echo "$s $(date +%s.%N) ${ROW_SEQ:-0} $crate" >> "$LOGWRAP"
exit $rc
WRAP
chmod +x "$dir/logwrap.sh"
cargo_demo() {
  rm -rf "$abs/cargo-target" "$abs/compiles.$1"
  env -u YAKOGL_CHECK_JOBS -u MAKEFLAGS -u CARGO_MAKEFLAGS RUSTC_WRAPPER="$abs/logwrap.sh" LOGWRAP="$abs/compiles.$1" \
    YAKOGL_DEMO_TESTS=1 YAKOGL_CHECK_MEM_BUDGET_MB="$2" CARGO_TARGET_DIR="$abs/cargo-target" \
    YAKOGL_CHECK_TIMES="$abs/times.$1.tsv" \
    tools/check.sh --jobs 4 --cargo-demo "$crate/Cargo.toml" 2>&1 | sed 's/\x1b\[[0-9;]*m//g'
}
# overlap <log> <rows> <rows>: 0 when a compiler of the first rows ran while
# one of the second rows did.
overlap() {
  awk -v a=" $2 " -v b=" $3 " '{ s[NR] = $1; e[NR] = $2; r[NR] = " " $3 " " }
    END { for (i in s) for (j in s) if (index(a, r[i]) && index(b, r[j]) && s[i] < e[j] && s[j] < e[i]) exit 0; exit 1 }' "$1"
}
# most_units <log>: the most units the compilers at once took (by class: a
# build script, a test crate, the crate itself).
most_units() {
  awk -v o="$U_LIB" -v t="$U_TEST" -v b="$U_BUILD" \
    '{ u = $4 ~ /^build_script_/ ? b : $4 ~ /^t[0-9]$/ ? t : o; print $1, u; print $2, -u }' "$1" |
    sort -n | awk '{ n += $2; if (n > m) m = n } END { print m + 0 }'
}
out=$(cargo_demo many 999999)
expect "cargo: the rows passed (many slots)" '^check.sh: 4 ok, 0 failed, 0 gap' "$out"
# Fails on the code before issue #25313: one target directory, one build at a time.
checks=$((checks + 1))
overlap "$dir/compiles.many" "1 2" "3" ||
  { echo "FAIL cargo: the rows of features a and c did not compile at the same time"; sed 's/^/    /' "$dir/compiles.many"; fails=$((fails + 1)); }
checks=$((checks + 1))
[ "$(most_units "$dir/compiles.many")" -gt "$U_LIB" ] ||
  { echo "FAIL control: with room for many the compilers never took more than one crate's units at once"; fails=$((fails + 1)); }
# The table of that run, by its own name: the newest file of build/check-times
# is another run's when a second check.sh runs beside this self-test (the
# gate that runs this row is one).
times=$dir/times.many.tsv
dirs=$(awk -F'\t' 'NR > 1 { print $1, $16 }' "$times" | sort -n)
checks=$((checks + 1))
if [ "$(printf '%s\n' "$dirs" | sed -n 's/^[12] //p' | sort -u | wc -l)" != 1 ] ||
  [ "$(printf '%s\n' "$dirs" | cut -d' ' -f2- | sort -u | wc -l)" != 3 ] ||
  ! grep -q '^1 build-dev-a-' <<<"$dirs"; then
  echo "FAIL cargo: the times table does not give the two rows of a one directory and c and b their own:"
  printf '%s\n' "$dirs" | sed 's/^/    /'
  fails=$((fails + 1))
fi
# Room for one crate's class: its test crates (a smaller class) still fit
# several at once.
out=$(cargo_demo one $((U_LIB * U_MB)))
expect "cargo: the rows passed (one slot)" '^check.sh: 4 ok, 0 failed, 0 gap' "$out"
checks=$((checks + 1))
[ "$(most_units "$dir/compiles.one")" -le "$U_LIB" ] ||
  { echo "FAIL cargo: with room for one crate the compilers at once took more than its $U_LIB units"; sed 's/^/    /' "$dir/compiles.one"; fails=$((fails + 1)); }
# Fails on the code before issue #25313: with one slot the first row of `a`
# held it while its build script slept, so c compiled after a.
checks=$((checks + 1))
c_end=$(awk '$3 == 3 && $2 > m { m = $2 } END { printf "%.3f", m }' "$dir/compiles.one")
a_lib=$(awk '($3 == 1 || $3 == 2) && $4 == "yakogl_shaderc_mali" { print $1 }' "$dir/compiles.one" | sort -n | head -1)
awk -v c="$c_end" -v a="${a_lib:-0}" 'BEGIN { exit !(c > 0 && a > 0 && c < a) }' ||
  { echo "FAIL cargo: with one slot, c did not compile while a's row held the lock and no compiler (c ended $c_end, a's library started ${a_lib:-never})"
    sed 's/^/    /' "$dir/compiles.one"; fails=$((fails + 1)); }
checks=$((checks + 1))
awk '/ t[0-9]$/' "$dir/compiles.one" | awk '{ print $1, 1; print $2, -1 }' | sort -n | awk '{ n += $2; if (n > m) m = n } END { exit !(m >= 2) }' ||
  { echo "FAIL cargo: with room for one crate, the test crates (a smaller class) did not compile at once"; sed 's/^/    /' "$dir/compiles.one"; fails=$((fails + 1)); }
# The jobserver's FIFO is outside the checkout, and a cargo that cargo starts
# (an external subcommand, as nextest is) can open it.
bin="$dir/bin"
mkdir -p "$bin"
cat > "$bin/cargo-jsprobe" <<'PROBE'
#!/bin/sh
case "$CARGO_MAKEFLAGS" in
*"fifo:$PROBE_CHECKOUT/"*) echo "the jobserver is inside the checkout: $CARGO_MAKEFLAGS"; exit 1 ;;
*--jobserver-auth=fifo:/*) ;;
*) [ -n "${PROBE_ANY_FORM-}" ] || { echo "no jobserver path in: $CARGO_MAKEFLAGS"; exit 1; } ;;
esac
exec cargo metadata --no-deps --offline --format-version 1 --manifest-path "$PROBE_CHECKOUT/Cargo.toml" > /dev/null
PROBE
chmod +x "$bin/cargo-jsprobe"
probe() {
  env -u YAKOGL_CHECK_JOBS -u MAKEFLAGS -u CARGO_MAKEFLAGS PROBE_CHECKOUT="$PWD" PATH="$bin:$PATH" \
    YAKOGL_DEMO_ROW_NAME="nested cargo" YAKOGL_DEMO_ROW="$1" CARGO_TARGET_DIR="${2:-$dir/target}" \
    tools/check.sh --jobs 4 --pool-demo "$dir" 2>&1 | sed 's/\x1b\[[0-9;]*m//g'
}
out=$(probe 'cargo jsprobe')
expect "jobserver: a nested cargo opens it, and it is not under the checkout" '^ok    demo    nested cargo' "$out"
# The cached diagnostic: made by a real cargo (the build script removes the
# FIFO when it runs, so the build script's own rustc, started before it, opens
# it and the lib's rustc, started after it, cannot -- one unit stores the
# warning, however loaded the host; a timer did not, on a busy gate), then seen by
# check.sh before the rows. The same unit is built again with nothing changed
# and a clean environment: cargo prints the stored warning (the known positive
# of the pattern the purge searches for).
abs=$PWD/$dir
mkdir -p "$dir/crate/src"
printf '[package]\nname = "jsprobe"\nversion = "0.0.0"\nedition = "2021"\n\n[workspace]\n' > "$dir/crate/Cargo.toml"
printf 'fn main() { if let Some(p) = std::env::var_os("JSPROBE_FIFO") { let _ = std::fs::remove_file(p); } }\n' \
  > "$dir/crate/build.rs"
: > "$dir/crate/src/lib.rs"
# The live case stays red: a row whose rustc cannot open its jobserver. Made
# the way the known positive below makes it (a FIFO there when cargo starts,
# gone when the lib's rustc opens it), in a copy of the crate and a target
# directory of their own. A jobserver path that never existed does not do it:
# cargo then runs a jobserver of its own and its rustc never sees the path,
# and a nested `cargo metadata` starts no rustc at all, so that control was
# red on one run and green on the next (cargo 1.94.0-nightly 2025-12-13).
ctl=$PWD/$dir/control
cp -r "$dir/crate" "$ctl"
out=$(probe "mkfifo '$ctl/js' && exec 7<> '$ctl/js' && printf '++' >&7 && cd '$ctl' && env -u RUSTC_WRAPPER \
  JSPROBE_FIFO='$ctl/js' MAKEFLAGS='-j2 --jobserver-auth=fifo:$ctl/js' CARGO_MAKEFLAGS='-j2 --jobserver-auth=fifo:$ctl/js' \
  cargo build" "$ctl/target")
expect "control: the row sees a jobserver that cannot be opened" '^FAIL  demo    nested cargo: [0-9]+ warning' "$out"
expect "control: it is the jobserver's warning" 'failed to connect to jobserver' "$out"
mkfifo "$abs/js"
exec 8<> "$abs/js"
printf '+++' >&8
first=$(cd "$dir/crate" && env -u RUSTC_WRAPPER CARGO_TARGET_DIR="$abs/target" MAKEFLAGS="-j4 --jobserver-auth=fifo:$abs/js" \
  CARGO_MAKEFLAGS="-j4 --jobserver-auth=fifo:$abs/js" JSPROBE_FIFO="$abs/js" cargo build 2>&1)
exec 8>&-
checks=$((checks + 1))
if ! grep -q 'failed to connect to jobserver' <<<"$first"; then
  echo "FAIL known positive: a build whose FIFO went away did not print the warning"
  printf '%s\n' "$first" | sed 's/^/    /' | tail -8
  fails=$((fails + 1))
fi
again=$(cd "$dir/crate" && env -u RUSTC_WRAPPER -u MAKEFLAGS -u CARGO_MAKEFLAGS CARGO_TARGET_DIR="$abs/target" cargo build 2>&1)
expect "known positive: cargo replays the stored warning to a clean build" 'failed to connect to jobserver' "$again"
# Where cargo keeps it: .fingerprint/<unit>/, or <pkg>/<hash>/fingerprint/ in
# the build-dir layout of Cargo 1.100.0 and later. Other units may keep one
# too: a build script's holds an unused_extern record, and the warning as
# well when its compiler also started after the FIFO went (seen with the
# 2026-10 nightly under a loaded gate). The one meant is the library's file
# with the warning; the purge counts every file that has it.
holders=$(find "$dir/target" \( -path '*/.fingerprint/*' -o -path '*/fingerprint/*' \) -name 'output-*' -type f \
  -exec grep -l -F 'failed to connect to jobserver' {} +)
nholders=$(printf '%s\n' "$holders" | grep -c .)
stored=$(printf '%s\n' "$holders" | grep '/output-lib-jsprobe$')
checks=$((checks + 1))
[ "$(printf '%s\n' "$stored" | grep -c .)" -eq 1 ] || { echo "FAIL known positive: expected the library's stored output file, found: $holders"; fails=$((fails + 1)); }
printf '{"message":"unused variable: x","level":"warning"}\n' >> "$stored"
# A diagnostic that only contains the words in a source snippet is not the jobserver's.
printf '{"message":"unused variable: y","spans":[{"text":"failed to connect to jobserver"}],"level":"warning"}\n' >> "$stored"
out=$(probe 'true')
expect "purge: it names the file it edits" "^check.sh: purged the cached jobserver diagnostic from .*/output-" "$out"
expect "purge: it says how many files it cleaned" "^check.sh: removed cached 'failed to connect to jobserver' diagnostics of an earlier build from $nholders file" "$out"
checks=$((checks + 1))
if grep -q '"message":"failed to connect to jobserver' "$stored"; then
  echo "FAIL purge: the stored warning is still in $stored"
  fails=$((fails + 1))
fi
checks=$((checks + 1))
grep -q 'unused variable: x' "$stored" || { echo "FAIL purge: it removed a diagnostic that is not about the jobserver"; fails=$((fails + 1)); }
checks=$((checks + 1))
grep -q '"text":"failed to connect to jobserver"' "$stored" || { echo "FAIL purge: it removed a diagnostic whose snippet only contains the words"; fails=$((fails + 1)); }
again=$(cd "$dir/crate" && env -u RUSTC_WRAPPER -u MAKEFLAGS -u CARGO_MAKEFLAGS CARGO_TARGET_DIR="$abs/target" cargo build 2>&1)
checks=$((checks + 1))
if grep -q '"message":"failed to connect to jobserver' <<<"$again"; then
  echo "FAIL purge: a clean build still prints the warning"
  fails=$((fails + 1))
fi
# A nested check.sh (a jobserver in its environment: it runs inside a row of an
# outer run) does not purge: the outer run owns the target directory's files
# and its sibling rows' cargo writes them.
cp "$stored" "$dir/stored.keep"
printf '{"message":"failed to connect to jobserver from environment variable `CARGO_MAKEFLAGS`","level":"warning"}\n' >> "$stored"
cp "$stored" "$dir/stored.nested"
out=$(env -u YAKOGL_CHECK_JOBS MAKEFLAGS="-j2 --jobserver-auth=fifo:$abs/nonexistent" CARGO_MAKEFLAGS="-j2 --jobserver-auth=fifo:$abs/nonexistent" \
  CARGO_TARGET_DIR="$abs/target" tools/check.sh --jobs 4 --pool-demo "$dir" 2>&1 | sed 's/\x1b\[[0-9;]*m//g')
checks=$((checks + 1))
if grep -q 'purged the cached' <<<"$out"; then
  echo "FAIL nested: a check.sh inside a row purged"
  fails=$((fails + 1))
fi
checks=$((checks + 1))
cmp -s "$stored" "$dir/stored.nested" || { echo "FAIL nested: a check.sh inside a row edited the stored output"; fails=$((fails + 1)); }
# Nor does a check.sh that a self-test in a row starts without the jobserver:
# the outer run has been through the directory. The control is the first
# purge above; the name of another directory does not stop it.
out=$(YAKOGL_CHECK_PURGED=$(realpath "$abs/target") probe 'true')
checks=$((checks + 1))
cmp -s "$stored" "$dir/stored.nested" || { echo "FAIL purged: the outer run's directory was walked again"; fails=$((fails + 1)); }
out=$(YAKOGL_CHECK_PURGED=$(realpath "$abs") probe 'true')
expect "purged: another directory is still cleaned" '^check.sh: purged the cached jobserver diagnostic from .*/output-' "$out"
# A self-test row (selftest_row) whose self-test exits 77, a host input it
# needs missing (no cc, for one), is a gap row with the self-test named, not
# a failure; the control: one that exits 1 is still a failed row.
printf 'echo "selftest: no cc"\nexit 77\n' > "$dir/st77.sh"
printf 'echo "selftest: 1 failed"\nexit 1\n' > "$dir/st1.sh"
out=$(YAKOGL_DEMO_SELFTEST="$dir/st77.sh" demo 1)
expect "selftest 77: a gap row" '^gap   demo    selftest: an input is missing \(a gap is not a pass\)' "$out"
expect "selftest 77: the self-test is named" "^check.sh: $dir/st77.sh exited 77: a host input it needs is missing, so the row is a gap" "$out"
expect "selftest 77: the counts" '^check.sh: 7 ok, 2 failed, 2 gap\(s\)' "$out"
out=$(YAKOGL_DEMO_SELFTEST="$dir/st1.sh" demo 1)
expect "selftest 1: still a failed row" '^check.sh: 7 ok, 3 failed, 1 gap\(s\)' "$out"
# The sweep runs where check.sh puts its jobserver: under TMPDIR, or under
# /tmp when TMPDIR is inside the checkout (a self-test row's TMPDIR is).
base=$(realpath -m "${TMPDIR:-/tmp}")
case "$base/" in "$(realpath "$PWD")/"*) base=/tmp ;; esac
sweep=$(mktemp -d "$base/check-pool-sweep.XXXXXX") || exit 2
trap 'rm -rf "$dir" "$sweep"' EXIT
# The sweep: a directory whose lock is held is not swept, whatever its pid
# says; one whose lock is free is. (Pid 999999999 is not a live process.)
mkdir -p "$sweep/yakogl-check-js.999999999.held"
: > "$sweep/yakogl-check-js.999999999.held/lock"
exec 6> "$sweep/yakogl-check-js.999999999.held/lock"
flock -n 6
out=$(TMPDIR="$sweep" probe 'true')
checks=$((checks + 1))
[ -d "$sweep/yakogl-check-js.999999999.held" ] || { echo "FAIL sweep: a directory with a held lock was removed"; fails=$((fails + 1)); }
exec 6>&-
out=$(TMPDIR="$sweep" probe 'true')
checks=$((checks + 1))
[ ! -d "$sweep/yakogl-check-js.999999999.held" ] || { echo "FAIL sweep: a directory with a free lock was not removed"; fails=$((fails + 1)); }
# A directory not yet named (yakogl-check-jsnew.*: made, its lock not yet
# held) is left while its run lives and swept when the run is gone.
mkdir -p "$sweep/yakogl-check-jsnew.$$.live" "$sweep/yakogl-check-jsnew.999999999.dead"
out=$(TMPDIR="$sweep" probe 'true')
checks=$((checks + 1))
[ -d "$sweep/yakogl-check-jsnew.$$.live" ] || { echo "FAIL sweep: an unnamed directory of a live run was removed"; fails=$((fails + 1)); }
checks=$((checks + 1))
[ ! -d "$sweep/yakogl-check-jsnew.999999999.dead" ] || { echo "FAIL sweep: an unnamed directory of a gone run was not removed"; fails=$((fails + 1)); }
rm -rf "$sweep/yakogl-check-jsnew.$$.live"
# --until <T>: a row that would start at or after T is left out and
# counted apart, and the reader of a lane whose writer was left out is left
# out too instead of waiting (timeout: a wait is a failure, not a hang). A
# row not run is not a pass: with no failure and no gap the run exits 3;
# the demo's gap keeps it 1.
until_demo() {
  timeout 300 env -u YAKOGL_CHECK_JOBS -u MAKEFLAGS -u CARGO_MAKEFLAGS YAKOGL_CHECK_MEM_BUDGET_MB=999999 \
    tools/check.sh --jobs 4 "$@" --until 1 --pool-demo "$dir" 2>&1 | sed -u 's/\x1b\[[0-9;]*m//g'
  echo "rc=${PIPESTATUS[0]}"
}
out=$(until_demo)
expect "until: a row is left out" '^left  demo    passes \(not started: --until passed; not run, not a pass\)$' "$out"
expect "until: the lane's reader is left out, not waiting" '^left  demo    reads the lane.s file \(not started' "$out"
expect "until: counted apart" ', 9 rows not started by --until \(not run: not a pass\)' "$out"
expect "until: a gap keeps the exit status 1" '^rc=1$' "$out"
out=$(until_demo --only 'demo    passes')
expect "until, no failure and no gap: exit 3" '^rc=3$' "$out"
expect "until, no failure and no gap: not clean" '^check.sh: not complete: 1 row\(s\) were not started before --until' "$out"
# --stop-at-failure: once a row has failed, every later row is left out
# and counted apart; the failed row is named again at the end and the run
# is red. The demo's first failure is its second row ("warns"). Two ways
# to the same log: one row at a time (the row is left where the script
# reaches it), and a pool of one core with four jobs (the next row waits
# for the failing row's place and is left when the wait ends: it has no
# time window, the failed row leaves its mark before its process ends).
# The control is the run without the option above: 7 ok, 2 failed.
stop_demo() {
  timeout 300 env -u YAKOGL_CHECK_JOBS -u MAKEFLAGS -u CARGO_MAKEFLAGS YAKOGL_CHECK_MEM_BUDGET_MB=999999 \
    CARGO_TARGET_DIR="$demo_target" YAKOGL_CHECK_POOL_CORES="$2" \
    tools/check.sh --jobs "$1" --stop-at-failure --pool-demo "$dir" 2>&1 | sed -u 's/\x1b\[[0-9;]*m//g'
  echo "rc=${PIPESTATUS[0]}"
}
for how in "1 8" "4 1"; do
  # shellcheck disable=SC2086 # two words: the jobs and the pool's cores
  out=$(stop_demo $how)
  expect "stop, jobs and cores $how: the row before the failure ran" '^ok    demo    passes' "$out"
  expect "stop, jobs and cores $how: the next row is left out" '^left  demo    fails \(not started: a row failed, --stop-at-failure; not run, not a pass\)$' "$out"
  expect "stop, jobs and cores $how: the lane's reader is left out, not waiting" '^left  demo    reads the lane.s file \(not started: a row failed' "$out"
  expect "stop, jobs and cores $how: the counts" '^check.sh: 1 ok, 1 failed, 1 gap\(s\).*, 7 rows not started after a failed row \(not run: not a pass\)' "$out"
  expect "stop, jobs and cores $how: the failed row is named at the end" '^check.sh: failed: demo    warns$' "$out"
  expect "stop, jobs and cores $how: the run is red" '^rc=1$' "$out"
done
# Without the option the summary names both failed rows and no row is left.
expect "no stop: both failed rows are named at the end" '^check.sh: failed: demo    fails$' "$four"
checks=$((checks + 1))
if grep -q 'not started' <<<"$four"; then
  echo "FAIL no stop: a row was left out without --stop-at-failure"
  fails=$((fails + 1))
fi
PLANNED=83
echo "check_pool_selftest: $checks checks run (planned $PLANNED), $fails failed"
[ "$checks" -eq "$PLANNED" ] || { echo "FAIL the planned count $PLANNED is not the count run $checks"; fails=$((fails + 1)); }
[ "$fails" -eq 0 ]
