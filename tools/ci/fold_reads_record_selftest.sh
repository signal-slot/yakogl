#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/ci/fold_reads_record.sh in a repository made here, with the tree's
# tools/check_reads.py, a stand-in fetch_reads_record.py (it copies a fixture
# or exits as told) and a stand-in check.sh (it prints the file `defs` of the
# commit it is asked for, as the listing of the rows' definitions).
# gate-row: row: tools   a cut run's finished rows are folded into the previous reads record
# gate-row: run: bash tools/ci/fold_reads_record_selftest.sh
set -u
top=$(cd "$(dirname "$0")/../.." && pwd -P) || exit 2
t=$(mktemp -d) || exit 2
trap 'rm -rf "$t"' EXIT
bad=0
fail() { echo "fold_reads_record_selftest: FAIL: $*"; bad=1; }
r=$t/tree
mkdir -p "$r/tools/ci" "$r/docs" || exit 2
cp "$top/tools/ci/fold_reads_record.sh" "$r/tools/ci/" && cp "$top/tools/check_reads.py" "$r/tools/" || exit 2
cat > "$r/tools/ci/fetch_reads_record.py" <<'PY'
import os, shutil, sys, time
time.sleep(float(os.environ.get("FAKE_SLEEP", "0")))
if os.environ.get("FAKE_PREV"):
    shutil.copy(os.environ["FAKE_PREV"], sys.argv[1])
sys.exit(int(os.environ.get("FAKE_FETCH", "0")))
PY
cat > "$r/tools/check.sh" <<'SH'
cd "$YAKOGL_CHECK_ROOT" || exit 2
[ "${YAKOGL_CHECK_ROW_DEFS-}" = 1 ] || exit 2
# a listing without the record's functions is not the one to compare
grep -q $'^kept\tran_fn$' "${YAKOGL_CHECK_ROW_FNS:-/dev/null}" || exit 2
if [ -n "${YAKOGL_CHECK_ROWS_AT-}" ]; then git show "$YAKOGL_CHECK_ROWS_AT:defs"; else cat defs; fi
SH
echo build/ > "$r/.gitignore"
echo a > "$r/docs/same.md"
echo a > "$r/docs/read.md"
# defs <hash of row `redefined`>
defs() {
  printf 'rowdef\t%s\n' $'ended\t1' $'failed\t1' $'kept\t1' $'read\t1' $'redefined\t'"$1"
  printf 'machinery\tsetup\t1\n'
}
g() { git -C "$r" -c user.name=t -c user.email=t@t "$@"; }
defs 1 > "$r/defs"
g init -q && g add . && g commit -qm old || exit 2
old=$(g rev-parse HEAD)
defs 2 > "$r/defs"
echo b > "$r/docs/read.md"
g commit -qam new || exit 2
new=$(g rev-parse HEAD)

# prev.json: the previous record; rows/: in the cut run `ended` passed and
# `failed` failed, the others did not end
python3 -I - "$t" "$old" <<'PY' || exit 2
import json, os, sys
t, old = sys.argv[1:]
def r(*files, **k):
    return {**{n: [] for n in ("dirs", "probes", "git", "ls_names", "ls_contents")}, "files": list(files), **k}
rows = {l: r("docs/same.md") for l in ("ended", "failed", "redefined")}
rows.update({"kept": r("docs/same.md", fns=["ran_fn"]), "read": r("docs/read.md")})
json.dump({"commit": old, "rows": rows}, open(t + "/prev.json", "w"))
os.mkdir(t + "/rows")
for n, label, verdict, rec in ((1, "ended", "ok", {"ended": r("defs")}), (2, "failed", "fail", {})):
    open("%s/rows/%d" % (t, n), "w").write("%s\t%s\t1.1\t-\tbash\n" % (label, verdict))
    json.dump(rec, open("%s/rows/%d.json" % (t, n), "w"))
PY
# fold [<name>=<value>...]: the script on a new copy of the cut run's rows;
# its output in $out, its exit in $rc, the record (`none`, or its commit,
# mark and rows) in $got
fold() {
  rm -rf "$r/build/reads"
  mkdir -p "$r/build/reads" && cp -r "$t/rows" "$r/build/reads/rows" || exit 2
  run "$@"
}
run() {
  out=$(cd / && env "$@" bash "$r/tools/ci/fold_reads_record.sh" 2>&1); rc=$?
  got=$(record "$r/build/reads/record.json")
  [ -z "$(find "$r/build/reads" -name 'fold.*')" ] || fail "scratch files are left"
}
record() {
  [ -e "$1" ] || { echo none; return; }
  python3 -I -c '
import json, sys
r = json.load(open(sys.argv[1]))
print(r["commit"], r.get("folded"), " ".join("%s:%s" % (l, ",".join(v["files"])) for l, v in sorted(r["rows"].items())))' "$1"
}
# is <case> <exit> <record>
is() {
  [ "$rc" = "$2" ] || fail "$1: exit $rc, not $2: $out"
  [ "$got" = "$3" ] || fail "$1: the record is '$got', not '$3': $out"
}
alone="$new True ended:defs"

fold FAKE_PREV="$t/prev.json"
is "a cut run with a previous record" 0 "$new True ended:defs kept:docs/same.md"
fold FAKE_FETCH=1
is "a cut run without a previous record" 0 "$alone"

# a finished run: check.sh's record stands, byte for byte
mkdir -p "$r/build/reads"
printf '{"commit": "%s", "rows": {}}' "$new" > "$r/build/reads/record.json"
cp "$r/build/reads/record.json" "$t/finished.json"
run FAKE_PREV="$t/prev.json"
is "a finished run" 0 "$new None "
cmp -s "$t/finished.json" "$r/build/reads/record.json" || fail "a finished run: its record changed"

# errors: no record
fold FAKE_FETCH=2
is "the API cannot be read" 1 none
case "$out" in *"::warning"*) ;; *) fail "an error gives no warning: $out" ;; esac
echo '{"commit": ' > "$t/broken.json"
fold FAKE_PREV="$t/broken.json"
is "a previous record that cannot be read" 1 none
fold FAKE_PREV="$t/prev.json" FAKE_SLEEP=30 FOLD_READS_LIMIT=1
is "the time limit" 1 none
rm -rf "$r/build/reads" && mkdir -p "$r/build/reads" && cp -r "$t/rows" "$r/build/reads/rows" || exit 2
echo '{"ended": ' > "$r/build/reads/rows/1.json"
run FAKE_PREV="$t/prev.json"
is "the fold fails" 1 none

# a listing cut before its end, and one with a label twice: "no definition
# changed" must not be read from them
defs 2 | grep -v machinery > "$r/defs"
fold FAKE_PREV="$t/prev.json"
is "a listing that is cut" 0 "$alone"
{ defs 2; printf 'rowdef\tkept\t1\n'; } > "$r/defs"
fold FAKE_PREV="$t/prev.json"
is "a listing with a label twice" 0 "$alone"
g checkout -q -- defs

# nothing ended, or the run recorded nothing (a push run)
rm -rf "$r/build/reads/rows"/* "$r/build/reads/record.json"
run FAKE_PREV="$t/prev.json"
is "no row ended" 0 none
rm -rf "$r/build"
run FAKE_PREV="$t/prev.json" 2>/dev/null
is "no recording run" 0 none

[ "$bad" = 0 ] && echo "fold_reads_record_selftest: ok"
exit "$bad"
