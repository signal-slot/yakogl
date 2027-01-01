#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of the reads record (issue #25328): tools/reads/rowtrace.c (what
# a process tree reads), tools/check_reads.py (the record and the rows a
# change reaches by it) and tools/check.sh's use of a record
# (YAKOGL_CHECK_READS). A stand-in tree for the record and the plan, the
# real shim on a small shell row, then check.sh's plans of this tree with a
# record made here.
set -u
cd "$(dirname "$0")/.." || exit 2
top=$PWD
# shellcheck source=tools/selftest_checks.sh
. tools/selftest_checks.sh
checks_sites check has hasnt
fails=0
check() {
  checks_ran
  if [ "$2" -eq 0 ]; then echo "ok: $1"; else echo "FAIL: $1"; fails=$((fails + 1)); fi
}
# has <what> <line> <text> / hasnt <what> <line> <text>: the text has (not) the line
has() {
  checks_ran
  grep -qxF -- "$2" <<<"$3"
  check "$1" $?
}
hasnt() {
  checks_ran
  ! grep -qxF -- "$2" <<<"$3"
  check "$1" $?
}
command -v cc > /dev/null 2>&1 || { echo "check_reads_selftest: no cc for tools/reads/rowtrace.c"; exit 77; }
tmp=$(mktemp -d "${TMPDIR:-/tmp}/check_reads.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT

# A stand-in tree, committed: two documents, two tools, a listed directory,
# a package with a test, and build output .gitignore ignores.
tree=$tmp/tree
mkdir -p "$tree/docs" "$tree/tools" "$tree/data" "$tree/tests" || exit 1
for f in docs/a.md docs/b.md tools/a.sh tools/b.sh tools/c.py data/one.txt data/two.txt Cargo.toml tests/t.rs tests/v.rs; do
  echo "$f" > "$tree/$f"
done
echo build/ > "$tree/.gitignore"
git -C "$tree" init -q && git -C "$tree" add . && git -C "$tree" -c user.name=t -c user.email=t@t commit -qm t || exit 1
commit=$(git -C "$tree" rev-parse HEAD)
root=$(cd "$tree" && pwd -P)
# A trace as the shim writes it: one file per process, `P <parent>` first.
tr=$tmp/trace
mkdir "$tr" || exit 1
printf 'P 1.1\no %s/tools/a.sh\no %s/docs/a.md\n' "$root" "$root" > "$tr/10.5"   # row A's shell
printf 'P 10.5\ns %s/data/one.txt\n' "$root" > "$tr/11.6"                         # its child
printf 'P 11.6\nd %s/data\n' "$root" > "$tr/12.7"                                  # its grandchild
printf 'P 1.1\no %s/docs/b.md\n' "$root" > "$tr/20.5"                              # row B: not its program
printf 'P 1.1\no %s/tools/a.sh\n' "$root" > "$tr/30.5"                             # row C: failed
printf 'P 1.1\ng %s\x1frev-parse\x1fHEAD\ng %s\x1fshow\x1fHEAD:docs/b.md\n' "$root" "$root" > "$tr/40.5"   # row D
printf 'P 40.5\ne /usr/bin/git\ns %s/docs/a.md\no %s/tools/c.py\n' "$root" "$root" > "$tr/41.6"     # its git
printf 'P 1.1\ng %s\x1fgrep\x1f-n\x1fx\n' "$root" > "$tr/50.5"                    # row E
printf 'P 1.1\ng %s\x1fls-files\n' "$root" > "$tr/60.5"                            # row F
# its cargo: it looks at every file (not a read), its sources are its dep-info's
printf 'P 60.5\ne /usr/bin/cargo\ns %s/docs/b.md\nd %s/docs\n' "$root" "$root" > "$tr/61.6"
printf 'P 1.1\ng /elsewhere\x1fdiff\n' > "$tr/70.5"                                 # row G: another repository
printf 'P 1.1\n' > "$tr/90.5"                                                     # row I: cargo, no dep-info
printf 'P 90.5\ne /usr/bin/cargo\n' > "$tr/91.6"
# row J: cargo found a unit fresh; its fingerprint names the unit's dep-info
h=0123456789abcdef
mkdir -p "$tmp/target/debug/.fingerprint/pkg-$h" "$tmp/target/debug/deps" || exit 1
printf 'x: docs/b.md\n' > "$tmp/target/debug/deps/pkg-$h.d"
printf 'P 1.1\n' > "$tr/95.5"
printf 'P 95.5\ne /usr/bin/cargo\no %s/target/debug/.fingerprint/pkg-%s/dep-lib-pkg\n' "$tmp" "$h" > "$tr/96.6"
# row K: a cargo test row. Cargo lists tests/ and looks for a config file
# that is not there; the test binary, run by the row's shell, reads
# data/one.txt and looks for data/opt.txt, which is not there.
printf 'P 1.1\n' > "$tr/100.5"
printf 'P 100.5\ne /usr/bin/cargo\nd %s/tests\ns %s/tests/t.rs\ns %s/.cargo/config.toml\n' "$root" "$root" "$root" > "$tr/101.6"
printf 'P 100.5\ne %s/target/debug/deps/t-%s\no %s/data/one.txt\ns %s/data/opt.txt\n' "$tmp" "$h" "$root" "$root" > "$tr/102.7"
# row L: git ls-files with pathspecs, from the top and from tools/
printf 'P 1.1\ng %s\x1fls-files\x1f-z\x1f--\x1fdata\ng %s/tools\x1fls-files\x1fc.py\ng %s\x1fls-files\x1f-s\x1fdocs\n' \
  "$root" "$root" "$root" > "$tr/110.5"
# row M: lists the top of the tree, looks for tools/new.sh and for build
# output (ignored)
printf 'P 1.1\nd %s\ns %s/tools/new.sh\ns %s/build/x.o\n' "$root" "$root" "$root" > "$tr/120.5"
# row N: ls-files with a magic pathspec: every name
printf 'P 1.1\ng %s\x1fls-files\x1f:!docs\n' "$root" > "$tr/130.5"
# row O: git grep with a pathspec (check_rows.py's, at each start of
# check.sh); row Q: git grep at a revision, which is not the work tree
printf 'P 1.1\ng %s\x1fgrep\x1f-n\x1f-I\x1f-E\x1f^gate:\x1f--\x1f*.rs\n' "$root" > "$tr/140.5"
printf 'P 1.1\ng %s\x1fgrep\x1f-n\x1fx\x1fHEAD\x1f--\x1f*.rs\n' "$root" > "$tr/150.5"
# row U: asks whether its scratch file under build/ (ignored) is tracked;
# row V: git with the --git-dir of another repository, from inside the
# tree; row W: with the tree's own
printf 'P 1.1\ng %s\x1fls-files\x1f--error-unmatch\x1f--\x1fbuild/s/tree.txt\n' "$root" > "$tr/160.5"
printf 'P 1.1\ng %s/tools\x1f--git-dir=../../other/.git\x1fdiff\n' "$root" > "$tr/170.5"
printf 'P 1.1\ng %s/tools\x1f--git-dir\x1f%s/.git\x1fdiff\n' "$root" "$root" > "$tr/180.5"
# row X: reads the package's manifest (a cargo row of the package)
printf 'P 1.1\no %s/Cargo.toml\n' "$root" > "$tr/190.5"
# row Y: built every target of tests/ (it read the roots of two of them)
printf 'P 1.1\no %s/tests/t.rs\no %s/tests/v.rs\n' "$root" "$root" > "$tr/200.5"
mkdir "$tmp/deps" || exit 1
printf 'target/x.d: tools/c.py\n\ntools/c.py:\n' > "$tmp/x.d"
printf 'cargo:rerun-if-changed=%s/docs\n' "$root" > "$tmp/output"
printf 'd %s\nb %s\n' "$tmp/x.d" "$tmp/output" > "$tmp/deps/F"
printf 't: tests/t.rs\n# env-dep:CARGO_PKG_NAME=t\n' > "$tmp/t.d"
printf 'd %s\n' "$tmp/t.d" > "$tmp/deps/K"
{
  printf 'A\tok\t10.5\t-\tbash\ttools/a.sh\n'
  printf 'B\tok\t20.5\t-\tbash\ttools/b.sh\n'
  printf 'C\tfail\t30.5\t-\tbash\ttools/a.sh\n'
  printf 'D\tok\t40.5\t-\tgit_show\n'
  printf 'E\tok\t50.5\t-\tgit_grep\n'
  printf 'F\tok\t60.5\t%s\tcargo_test\n' "$tmp/deps/F"
  printf 'G\tok\t70.5\t-\tother_repo\n'
  printf 'H\tok\t80.5\t-\tnothing_traced\n'
  printf 'I\tok\t90.5\t%s\tcargo_test\n' "$tmp/deps/I"
  printf 'J\tok\t95.5\t%s\tcargo_build\n' "$tmp/deps/J"
  printf 'K\tok\t100.5\t%s\tcargo_test\n' "$tmp/deps/K"
  printf 'L\tok\t110.5\t-\tls_files\n'
  printf 'M\tok\t120.5\t-\tlooks\n'
  printf 'N\tok\t130.5\t-\tls_files\n'
  printf 'O\tok\t140.5\t-\tgit_grep_spec\n'
  printf 'Q\tok\t150.5\t-\tgit_grep_rev\n'
  printf 'U\tok\t160.5\t-\tls_scratch\n'
  printf 'V\tok\t170.5\t-\tother_git_dir\n'
  printf 'W\tok\t180.5\t-\town_git_dir\n'
  printf 'X\tok\t190.5\t-\tmanifest\n'
  printf 'Y\tok\t200.5\t-\tall_targets\n'
} > "$tmp/rows.tsv"
(cd "$tree" && python3 -I "$top/tools/check_reads.py" reduce "$tr" "$tmp/rows.tsv" "$commit" "$tmp/record.json")
check "reduce: the record is made" $?
rec=$(python3 -I -c '
import json, sys
r = json.load(open(sys.argv[1]))
print("commit " + r["commit"])
for label, v in sorted(r["rows"].items()):
    for k in sorted(v):
        if k == "cargo":
            for n in sorted(v[k]):
                print(label + " cargo." + n + " " + " ".join(v[k][n]))
        else:
            print(label + " " + k + " " + " ".join(x or "." for x in v[k]))' "$tmp/record.json")
has "reduce: the record names its commit" "commit $commit" "$rec"
has "reduce: a row's files, its children's and grandchildren's included" "A files data/one.txt docs/a.md tools/a.sh" "$rec"
has "reduce: a directory a row listed" "A dirs data" "$rec"
hasnt "reduce: a row whose own program is not among its reads has no record (the trace missed what it ran)" "B files docs/b.md" "$rec"
hasnt "reduce: a row that failed has no record (its reads stop where it failed)" "C files tools/a.sh" "$rec"
has "reduce: git show <rev>:<path> reads the path, git rev-parse no file, git's own looks are not reads" "D files docs/b.md" "$rec"
has "reduce: git grep reads every file" "E git contents" "$rec"
has "reduce: git ls-files of the whole tree reads every name" "F git names" "$rec"
has "reduce: cargo's own looks are not reads; its units' dep-info names them" "F files tools/c.py" "$rec"
has "reduce: a build script's inputs that nothing else read are its cargo's (the directory it names, file by file)" \
  "F cargo.build docs/a.md docs/b.md" "$rec"
has "reduce: a directory a build script's rerun-if-changed names is listed" "F dirs docs" "$rec"
hasnt "reduce: a row that ran cargo with no dep-info has no record" "I files " "$rec"
has "reduce: a unit cargo found fresh is known by its fingerprint" "J files docs/b.md" "$rec"
has "reduce: git in another repository reads nothing of the tree" "G git " "$rec"
hasnt "reduce: a row the trace never saw has no record" "H files " "$rec"
# issue #25328: a test row read every file the test cache's key listed, so
# one change there reached every test row. Now a binary's own reads are its
# row's.
has "reduce: a test binary's reads at run time are its row's, and nothing else of the test tree" \
  "K files data/one.txt tests/t.rs" "$rec"
has "reduce: a path a test binary or cargo looked for and did not find is a probe" "K probes .cargo/config.toml data/opt.txt" "$rec"
has "reduce: cargo's listing of tests/ is not in the record (discovery: plan answers it by the manifest)" "K dirs " "$rec"
has "reduce: the pathspecs of ls-files that prints names, from the top and from a directory" "L ls_names data tools/c.py" "$rec"
has "reduce: ls-files -s prints what the contents are" "L ls_contents docs" "$rec"
has "reduce: ls-files with pathspecs reads no whole tree" "L git " "$rec"
has "reduce: the top of the tree listed (\"\", printed .)" "M dirs ." "$rec"
has "reduce: a probe that .gitignore ignores is not kept" "M probes tools/new.sh" "$rec"
has "reduce: ls-files with a magic pathspec reads every name" "N git names" "$rec"
has "reduce: git grep -- <pathspec> reads the contents under its pathspec" "O ls_contents *.rs" "$rec"
has "reduce: git grep -- <pathspec> reads no whole tree" "O git " "$rec"
has "reduce: git grep at a revision reads every file (not narrowed)" "Q git contents" "$rec"
has "reduce: a pathspec naming a path .gitignore ignores reads nothing of the tree" "U ls_names " "$rec"
has "reduce: git with another repository's --git-dir reads nothing of the tree" "V git " "$rec"
has "reduce: git with the tree's own --git-dir reads every file" "W git contents" "$rec"

# plan <stale labels> <base> <paths...>: tools/check_reads.py plan in the stand-in tree
plan() {
  printf '%s\n' "$1" > "$tmp/stale"
  shift
  (cd "$tree" && python3 -I "$top/tools/check_reads.py" plan "$tmp/record.json" "$tmp/stale" "$@")
}
out=$(plan "" HEAD docs/a.md)
has "plan: a row the record answers for is valid" "valid A" "$out"
# issue #25243: tools/cts/RESULTS.md, read by one tools row (cts-selftest
# check 38), changed alone; the docs scope did not reach that row and main
# stayed red for 30 hours. Now the document reaches the row that read it.
has "plan: the #25243 case, a document reaches the row that read it" "want A" "$out"
hasnt "plan: a row that did not read the document is not reached" "want D" "$out"
has "plan: a row that reads every file is reached by any path" "want E" "$out"
has "plan: an ls-files -s pathspec is reached by a changed content under it" "want L" "$out"
out=$(plan "" HEAD tools/a.sh)
hasnt "plan: a row that reads the names is not reached by a changed content" "want F" "$out"
hasnt "plan: git grep -- '*.rs' is not reached by a changed shell script" "want O" "$out"
out=$(plan "" HEAD tests/t.rs)
has "plan: git grep -- '*.rs' is reached by a changed .rs file" "want O" "$out"
out=$(plan "A" HEAD docs/a.md)
hasnt "plan: a row whose definition changed since the record runs, its record does not answer" "valid A" "$out"

# c35b3702 (plan #374): it added a table to docs/es3-cts-failures.md; a
# self-test that read the document was not reached by the diff, its own gate
# passed and main stayed red 15 h. A diff of that one path must reach every
# row that reads the document, and a record that lost a reader's read of it
# must be seen as a reach that failed. Fixtures: tools/testdata/check_reads/c35b3702.
fx=$top/tools/testdata/check_reads/c35b3702
ctree=$tmp/c35b3702
cp -r "$fx/tree" "$ctree"
git -C "$ctree" init -q && git -C "$ctree" add . && git -C "$ctree" -c user.name=t -c user.email=t@t commit -qm t
check "c35b3702: the fixture tree is committed" $?
ccommit=$(git -C "$ctree" rev-parse HEAD)
sed "s/@COMMIT@/$ccommit/" "$fx/record.json" > "$tmp/c35-full.json"
sed "s/@COMMIT@/$ccommit/" "$fx/record-dropped.json" > "$tmp/c35-dropped.json"
: > "$tmp/c35-stale"
# c35_wants <record>: the rows a diff of docs/es3-cts-failures.md alone reaches
c35_wants() {
  (cd "$ctree" && python3 -I "$top/tools/check_reads.py" plan "$1" "$tmp/c35-stale" HEAD docs/es3-cts-failures.md)
}
# c35_reach <record>: fails when a row that reads the document is not reached
# (the readers are those the fixture tree's scripts stand for)
c35_reach() {
  local out
  out=$(c35_wants "$1") || return 2
  grep -qxF "want tools    check-gles3-failures-doc-selftest" <<<"$out" &&
    grep -qxF "want tools    check-gles3-failures-doc" <<<"$out"
}
out=$(c35_wants "$tmp/c35-full.json")
has "c35b3702: a diff of docs/es3-cts-failures.md alone reaches the self-test that reads it" \
  "want tools    check-gles3-failures-doc-selftest" "$out"
has "c35b3702: and the row that checks the document" "want tools    check-gles3-failures-doc" "$out"
hasnt "c35b3702: not a row that reads neither" "want tools    unrelated" "$out"
c35_reach "$tmp/c35-full.json"
check "c35b3702: the reach of every reader of the document holds" $?
c35_reach "$tmp/c35-dropped.json"
check "c35b3702: a reader left out of the selection fails the reach" $((!$?))
# the same by the check mode: the record that lost the self-test's read of
# the document, as the selection, leaves that read not covered
out=$(cd "$ctree" && python3 -I "$top/tools/check_reads.py" check "$tmp/c35-full.json" "$tmp/c35-dropped.json")
check "c35b3702: check fails when the selection lost a reader's read of the document" $((!$?))
has "c35b3702: check names the row and the path" \
  "row tools    check-gles3-failures-doc-selftest reads tracked path docs/es3-cts-failures.md (files), not covered" "$out"
(cd "$ctree" && python3 -I "$top/tools/check_reads.py" check "$tmp/c35-full.json" > /dev/null)
check "c35b3702: check passes on the full record" $?

# The check mode (plan criterion c13): every read a row made must reach the
# row by the selection record. Fixtures: tools/testdata/check_reads/check-mode.
fx=$top/tools/testdata/check_reads/check-mode
mtree=$tmp/check-mode
cp -r "$fx/tree" "$mtree"
git -C "$mtree" init -q && git -C "$mtree" add . && git -C "$mtree" -c user.name=t -c user.email=t@t commit -qm t
check "check: the fixture tree is committed" $?
mcommit=$(git -C "$mtree" rev-parse HEAD)
for f in record covering undeclared; do
  sed "s/@COMMIT@/$mcommit/" "$fx/$f.json" > "$tmp/check-$f.json" || exit 1
done
# check_mode <args>: tools/check_reads.py check in the fixture tree
check_mode() {
  (cd "$mtree" && python3 -I "$top/tools/check_reads.py" check "$@")
}
check_mode "$tmp/check-record.json" "$tmp/check-covering.json" > /dev/null
check "check: every read covered by the selection (the same reads, or wider): exit 0" $?
check_mode "$tmp/check-record.json" > /dev/null
check "check: a record against itself: exit 0" $?
out=$(check_mode "$tmp/check-record.json" "$tmp/check-undeclared.json")
check "check: a read the selection does not declare: exit 1" $(($? != 1))
has "check: a file the row read and the selection does not name" \
  "row tools    reader reads tracked path docs/doc.md (files), not covered" "$out"
has "check: the whole tree's contents read, the selection only its names" \
  "row tools    whole reads every tracked path's contents (git), not covered" "$out"
hasnt "check: a listed directory the selection lists too is covered" \
  "row tools    reader reads tracked path data (dirs), not covered" "$out"
hasnt "check: a path looked for that the selection looks for too is covered" \
  "row tools    reader looks for path data/opt.txt (probes), not covered" "$out"
grep -q '^row tools    new ' <<<"$out"
check "check: a row the selection has no record of runs for any change: its reads are covered" $((!$?))
out=$(check_mode "$tmp/check-record.json" "$tmp/check-covering.json")
hasnt "check: an ls-files pathspec of names, read as contents in the selection, is covered" \
  "row tools    reader reads tracked path data (ls_names), not covered" "$out"
# with no file, as its gate row runs: the rows that ended in a recording run
# (READS_DIR/rows/*.json), each against itself; outside one, nothing to check
mkdir -p "$tmp/check-run/rows" || exit 1
python3 -I -c '
import json, sys
json.dump(json.load(open(sys.argv[1]))["rows"], open(sys.argv[2], "w"))' "$tmp/check-record.json" "$tmp/check-run/rows/1.json" || exit 1
(cd "$mtree" && YAKOGL_CHECK_READS_PRELOADED="$tmp/check-run" python3 -I "$top/tools/check_reads.py" check > /dev/null)
check "check: in a recording run, the records of the rows that ended: exit 0" $?
out=$(cd "$mtree" && env -u YAKOGL_CHECK_READS_PRELOADED python3 -I "$top/tools/check_reads.py" check)
check "check: outside a recording run: exit 0" $?
grep -q 'not a recording run' <<<"$out"
check "check: outside a recording run it says there is no record to check" $?
# The nightly's size (2026-12-22: 1543 rows, 1,686,246 reads; 0e958d2a8
# reverted a check that took about 38 ms a read): a synthetic record of
# this tree's tracked paths, made here and not kept, as the gate row checks
# it (the rows that ended in a recording run, each against itself), within
# a generous bound on a 4-CPU machine. One row's selection then loses one
# read: the check fails on it and names only it.
big=$tmp/check-big
mkdir -p "$big/rows" || exit 1
python3 -I - "$big" <<'EOF' || exit 1
import json, os, random, subprocess, sys
big = sys.argv[1]
files = sorted(subprocess.run(["git", "ls-tree", "-r", "--name-only", "HEAD"], capture_output=True, text=True, check=True).stdout.split("\n")[:-1])
dirs = sorted({os.path.dirname(f) for f in files} - {""})
rnd = random.Random(1543)
rows, n = {}, 0
for i in range(1543):
    r = {"files": rnd.sample(files, 1040), "dirs": rnd.sample(dirs, 40),
         "probes": [p + ".probe" for p in rnd.sample(files, 12)],
         "ls_contents": rnd.sample(dirs, 2), "ls_names": rnd.sample(dirs, 2)}
    if i % 50 == 0:
        r["git"] = ["names"]
    if i == 1:
        r["ls_contents"] = []  # its files are named by no pathspec it reads
    rows["tools    synthetic-%04d" % i] = r
    n += sum(len(v) for v in r.values())
for k in range(0, len(rows), 100):
    with open(os.path.join(big, "rows", "%d.json" % k), "w") as f:
        json.dump(dict(list(rows.items())[k:k + 100]), f)
with open(os.path.join(big, "record.json"), "w") as f:
    json.dump({"commit": "HEAD", "rows": rows}, f)
rows["tools    synthetic-0001"]["files"].pop(0)
with open(os.path.join(big, "selection.json"), "w") as f:
    json.dump({"commit": "HEAD", "rows": rows}, f)
print("check: the synthetic record: %d rows, %d reads" % (len(rows), n))
EOF
t0=$(date +%s%N)
out=$(YAKOGL_CHECK_READS_PRELOADED="$big" python3 -I tools/check_reads.py check)
rc=$?
secs=$(( ($(date +%s%N) - t0) / 1000000 ))
echo "check: the nightly-sized record took ${secs} ms: $(tail -n 1 <<<"$out")"
check "check: a nightly-sized record, as its gate row checks it: exit 0" $rc
[ "$secs" -le 120000 ]
check "check: a nightly-sized record is checked within 120 s (${secs} ms)" $?
out=$(python3 -I tools/check_reads.py check "$big/record.json" "$big/selection.json")
check "check: the nightly-sized record against a selection that lost one read: exit 1" $(($? != 1))
[ "$(grep -c '^row ' <<<"$out")" -eq 1 ] && grep -q '^row tools    synthetic-0001 reads tracked path ' <<<"$out"
check "check: and it names that read alone" $?
rm -rf "$big"

# Rule 1: a test row is reached by what its binaries read, not by the test tree.
out=$(plan "" HEAD data/two.txt)
hasnt "plan: a test row is not reached by a file its binaries did not read" "want K" "$out"
out=$(plan "" HEAD data/one.txt)
has "plan: a test row is reached by a file its binary read at run time" "want K" "$out"
hasnt "plan: an ls-files pathspec is not reached by a changed content when only names were printed" "want L" "$out"

# Rule 2: ls-files reaches by its pathspecs, for added and removed paths.
out=$(plan "" HEAD data/three.txt)
has "plan: an added path under an ls-files pathspec reaches the row" "want L" "$out"
has "plan: an added path reaches a row that reads every name" "want F" "$out"
has "plan: an added path reaches a row that reads every name through a magic pathspec" "want N" "$out"
out=$(plan "" HEAD tools/d.py)
hasnt "plan: an added path outside the ls-files pathspecs does not reach the row" "want L" "$out"

# Rule 3: an added path reaches the rows that list its directory or looked
# for it, and is wide only where the record cannot answer.
out=$(plan "" HEAD docs/new.md)
hasnt "plan: an added document is not wide: the record answers for it" "wide docs/new.md" "$out"
has "plan: an added path reaches a row that listed its directory" "want F" "$out"
hasnt "plan: an added path does not reach a row that listed another directory" "want A" "$out"
hasnt "plan: an added path does not reach a row that listed the top of the tree, which it does not change" "want M" "$out"
hasnt "plan: an added path does not reach a test row that did not list or look for it" "want K" "$out"
out=$(plan "" HEAD data/sub/x.txt)
has "plan: a path added in a new directory reaches the row that listed the directory it lands in" "want A" "$out"
out=$(plan "" HEAD tools/new.sh)
has "plan: an added path reaches a row that looked for it by name" "want M" "$out"
out=$(plan "" HEAD data/opt.txt)
has "plan: an added path reaches the test row whose binary looked for it" "want K" "$out"
out=$(plan "" HEAD .cargo/config.toml)
has "plan: an added path reaches the cargo row that looked for it" "want K" "$out"
out=$(plan "" HEAD NEW.md)
has "plan: an added path at the top reaches a row that listed the top" "want M" "$out"
out=$(plan "" HEAD tests/u.rs)
has "plan: an added target of a package is wide: cargo's discovery is not traced" "wide tests/u.rs" "$out"
has "plan: an added target of tests/ reaches the rows that built every target there" "want Y" "$out"
has "plan: through tests/ alone, which narrows such a row to the targets reached" "tests Y" "$out"
hasnt "plan: an added target of tests/ does not reach every reader of the manifest" "want X" "$out"
out=$(plan "" HEAD build.rs)
has "plan: an added build.rs is wide" "wide build.rs" "$out"
has "plan: an added build.rs reaches the rows that read its package's manifest" "want X" "$out"
hasnt "plan: an added target reaches no row that does not read the manifest" "want K" "$out"
out=$(plan "" HEAD tests/u.rs docs/a.md)
hasnt "plan: a row a path outside tests/ reaches is not narrowed" "tests A" "$out"
out=$(plan "" HEAD build/gen.rs)
has "plan: an added path .gitignore ignores reaches every row (its probes are not kept)" "every build/gen.rs" "$out"
git -C "$tree" rm -q data/two.txt || exit 1
out=$(plan "" HEAD data/two.txt)
has "plan: a path removed under a directory a row listed reaches it" "want A" "$out"
hasnt "plan: a path known at the record's commit is not wide" "wide data/two.txt" "$out"
hasnt "plan: a removed path that leaves its directory does not change the top's listing" "want M" "$out"
git -C "$tree" rm -q data/one.txt || exit 1
out=$(plan "" HEAD data/one.txt data/two.txt)
has "plan: removing the last files of a directory changes the listing above it" "want M" "$out"
git -C "$tree" reset -q --hard || exit 1

# The change from the record's commit to the base (the drift) reaches no
# row by itself; a path of the change that is new since the record reaches
# the readers of a file the drift modified whose text names it (a whole
# word: the path or its basename; for a Python file or a cargo target its
# stem too). A Rust file's module name, its stem or for mod.rs its
# directory, names it only in a Rust file of its own directory or of one
# above it. Any other stem is an ordinary word and names nothing.
echo edited >> "$tree/tools/c.py"
printf 'see tools/d.py\nmod zz;\nmod qq;\nthe cases of a slice\nimport pp\ncargo test --test tt\nread run/meta.txt\nthe tests\n' >> "$tree/docs/a.md"
printf 'mod zz;\nmod qq;\nmod tests;\n' >> "$tree/tests/t.rs"
git -C "$tree" -c user.name=t -c user.email=t@t commit -qam edit || exit 1
out=$(plan "" HEAD tools/b.sh)
has "plan: the change since the record is counted, its added paths apart" "drift 3 0" "$out"
has "plan: a row that read a file changed since the record still answers" "valid F" "$out"
hasnt "plan: the change since the record reaches no row by itself" "want A" "$out"
has "plan: a path that existed at the record reaches the rows that read it" "want E" "$out"
hasnt "plan: with no path new since the record, no file is searched for a name" "drift-new" "$out"
out=$(plan "" HEAD tools/d.py)
grep -qE '^drift-new 1 1 [0-9]+$' <<<"$out"
check "plan: a path new since the record, named by one file the drift modified" $?
has "plan: the readers of that file run (A read docs/a.md, which names tools/d.py)" "want A" "$out"
out=$(plan "" HEAD tools/e.py)
has "plan: a new path no modified file names reaches no reader of the drift" "drift-new 1 0 0" "$out"
hasnt "plan: so A does not run for it" "want A" "$out"
out=$(plan "" HEAD tests/zz/deep/zz.rs)
has "plan: a new module is named by a Rust file above it (mod zz in tests/t.rs, which K read)" "want K" "$out"
hasnt "plan: and not by another file that has the word (docs/a.md, which A read)" "want A" "$out"
out=$(plan "" HEAD src/draw/tests.rs)
has "plan: a new module is not named by a Rust file elsewhere (mod tests in tests/t.rs) nor by the word" "drift-new 1 0 0" "$out"
out=$(plan "" HEAD tests/tt.rs)
has "plan: a new cargo target is named by its bare stem (cargo test --test tt)" "want A" "$out"
out=$(plan "" HEAD tools/pp.py)
has "plan: a new Python file is named by its stem (import pp)" "want A" "$out"
out=$(plan "" HEAD log/new/cases.tsv log/new/slice.txt)
has "plan: a new data file is not named by its stem (the words cases and slice in docs/a.md)" "drift-new 2 0 0" "$out"
hasnt "plan: so A does not run for the words" "want A" "$out"
out=$(plan "" HEAD log/new/meta.txt)
has "plan: a new data file is named by its basename (run/meta.txt in docs/a.md)" "want A" "$out"
out=$(plan "" HEAD tests/qq/mod.rs)
has "plan: a new mod.rs is named by its directory (mod qq in tests/t.rs)" "want K" "$out"
out=$(plan "" HEAD tests/ww/mod.rs)
has "plan: the stem of mod.rs names nothing (tests/t.rs says mod, not ww)" "drift-new 1 0 0" "$out"
echo new > "$tree/data/late.txt" && git -C "$tree" add data/late.txt &&
  git -C "$tree" -c user.name=t -c user.email=t@t commit -qm late || exit 1
out=$(plan "" HEAD data/late.txt)
has "plan: a path the drift added is new since the record: the row that listed its directory at the record runs" "want A" "$out"
git -C "$tree" reset -q --hard HEAD~2 || exit 1

# Both of cargo's build-dir layouts, as fake target trees: the old one
# (<profile>/.fingerprint, deps, build/<pkg>-<hash>/output) and the new one
# (<profile>/build/<pkg>/<hash>/{fingerprint,out,run/stdout}). The lookup of a
# unit's sources gives the same for both, and the deps file's `b .../output`
# line (what check.sh writes) finds run/stdout when output is not there.
lay=$tmp/layouts
hu=fedcba9876543210
got=()
for kind in old new; do
  p=$lay/$kind/debug
  mkdir -p "$p" || exit 1
  if [ $kind = old ]; then
    mkdir -p "$p/.fingerprint/pkg-$hu" "$p/deps" "$p/build/pkg-$hu"
    printf 'x: docs/a.md tools/c.py\n' > "$p/deps/pkg-$hu.d"
    printf 'cargo::rerun-if-changed=data\n' > "$p/build/pkg-$hu/output"
    fp=$p/.fingerprint/pkg-$hu/dep-lib-pkg
  else
    mkdir -p "$p/build/pkg/$hu/fingerprint" "$p/build/pkg/$hu/out" "$p/build/pkg/$hu/run"
    printf 'x: docs/a.md tools/c.py\n' > "$p/build/pkg/$hu/out/pkg.d"
    printf 'cargo::rerun-if-changed=data\n' > "$p/build/pkg/$hu/run/stdout"
    fp=$p/build/pkg/$hu/fingerprint/dep-lib-pkg
  fi
  got[${#got[@]}]=$(cd "$tree" && python3 -I -c '
import sys
sys.path.insert(0, sys.argv[1])
import check_reads
s, i = check_reads.unit_sources([sys.argv[2]], sys.argv[3])
print(" ".join(sorted(p[len(sys.argv[3]) + 1:] for p in s | i)))' "$top/tools" "$fp" "$root")
done
has "layouts: the old layout's unit sources are found" "data docs/a.md tools/c.py" "${got[0]}"
has "layouts: the new layout's unit sources are the same" "${got[0]}" "${got[1]}"
via=$(cd "$tree" && python3 -I -c '
import sys
sys.path.insert(0, sys.argv[1])
import check_reads
s, i = check_reads.depinfo_lines(["b " + sys.argv[2] + "/output"], sys.argv[3])
print(" ".join(sorted(p[len(sys.argv[3]) + 1:] for p in i)))' "$top/tools" "$lay/new/debug/build/pkg/$hu" "$root")
has "layouts: a deps file's build output line finds run/stdout in the new layout" "data" "$via"

# The real shim on a small row: its shell's own builtins (a $(<file) read and
# a [ -f ] test), a child process and a git command, all under the tree.
cc -O2 -shared -fPIC -o "$tmp/rowtrace.so" tools/reads/rowtrace.c -ldl
check "the shim builds" $?
mkdir "$tmp/shim" || exit 1
(cd "$tree" && ROWTRACE_DIR="$tmp/shim" ROWTRACE_ROOT="$root" LD_PRELOAD="$tmp/rowtrace.so" \
  bash -c 'x=$(<docs/a.md); [ -f docs/b.md ]; cat tools/c.py > /dev/null; git rev-parse HEAD > /dev/null; cat /etc/hostname > /dev/null 2>&1; :')
events=$(cat "$tmp/shim"/* 2>/dev/null | sed "s#$root#ROOT#")
has "shim: a bash builtin's read in the row's own shell is seen" "o ROOT/docs/a.md" "$events"
has "shim: a bash builtin's test of a file is seen" "s ROOT/docs/b.md" "$events"
has "shim: a child's read is seen" "o ROOT/tools/c.py" "$events"
has "shim: a git command's words are written" "$(printf 'g ROOT\x1frev-parse\x1fHEAD')" "$events"
hasnt "shim: a path outside the tree is not written" "o /etc/hostname" "$events"

# git under the shim (issue #33659), in a tree of its own: a git process
# leaves its words and no path line, what git starts is traced in full, and
# the row's record is what it was when git's own looks were written too.
# tools/ssh.sh is run by git itself from the tree (an `x` line of git's, which
# the record holds); the alias runs through a shell. The script reads
# docs/f.md with a builtin of its own shell, which goes on in the trace file of
# the git fork that started it: no child of its own reads that file.
gtree=$tmp/gtree
mkdir -p "$gtree/docs" "$gtree/tools" "$tmp/gshim" || exit 1
for f in docs/a.md docs/b.md docs/c.md docs/d.md docs/e.rs docs/f.md; do echo "$f" > "$gtree/$f"; done
printf '#!/bin/sh\nread -r x < docs/f.md\ncat docs/d.md > /dev/null\nexit 1\n' > "$gtree/tools/ssh.sh" && chmod +x "$gtree/tools/ssh.sh" || exit 1
git -C "$gtree" init -q && git -C "$gtree" add . && git -C "$gtree" -c user.name=t -c user.email=t@t commit -qm t || exit 1
groot=$(cd "$gtree" && pwd -P)
(cd "$gtree" && ROWTRACE_DIR="$tmp/gshim" ROWTRACE_ROOT="$groot" LD_PRELOAD="$tmp/rowtrace.so" \
  bash -c 'x=$(<docs/a.md); git describe --always --dirty; git show HEAD:docs/b.md; git ls-files -- "*.rs"; git grep -h docs/e -- "*.rs" "docs/b*"
    git -c alias.c="!cat docs/c.md" c; env -u GIT_SSH_COMMAND GIT_SSH="$1/tools/ssh.sh" git ls-remote ssh://host.invalid/r; :' - "$groot" > /dev/null 2>&1)
events=$(cat "$tmp/gshim"/* 2>/dev/null | sed "s#$groot#ROOT#")
has "shim, git: git describe leaves its command words" "$(printf 'g ROOT\x1fdescribe\x1f--always\x1f--dirty')" "$events"
has "shim, git: git grep, which opens the files it searches, leaves its command words" \
  "$(printf 'g ROOT\x1fgrep\x1f-h\x1fdocs/e\x1f--\x1f*.rs\x1fdocs/b*')" "$events"
# the files whose only program is git, and the path lines in them
gfiles=$(for f in "$tmp/gshim"/*; do grep -q '^e .*/git$' "$f" && ! grep '^e ' "$f" | grep -qv '/git$' && echo "$f"; done)
[ -n "$gfiles" ] && ! (while read -r f; do cat "$f"; done <<<"$gfiles") | grep -q '^[osd] '
check "shim, git: a git process leaves no open, stat or listing line" $?
has "shim, git: a program git starts through a shell (an alias) is traced" "o ROOT/docs/c.md" "$events"
has "shim, git: a program git runs itself (its ssh) is traced" "o ROOT/docs/d.md" "$events"
has "shim, git: git's own run of a program in the tree is written" "x ROOT/tools/ssh.sh" "$events"
gshell=$(grep -lx "o $groot/docs/a.md" "$tmp/gshim"/* 2>/dev/null | head -1)
gparent=$(sed -n 's/^P //p' "$gshell" 2>/dev/null | head -1)
[ ! -e "$tmp/gshim/$gparent" ] || gshell=$tmp/gshim/$gparent   # $(<file) reads in a subshell
printf 'R\tok\t%s\t-\tbash\n' "${gshell##*/}" > "$tmp/grow.line"
(cd "$gtree" && python3 -I "$top/tools/check_reads.py" reduce-row "$tmp/gshim" "$tmp/grow.line" "$tmp/grow.json")
has "shim, git: the record of the row holds git's words, its run of a program and the reads of what it started" \
  '{"R":{"dirs":[],"files":["docs/a.md","docs/b.md","docs/c.md","docs/d.md","docs/f.md","tools/ssh.sh"],"git":["contents"],"imports":[],"ls_contents":["*.rs","docs/b*"],"ls_names":["*.rs"],"probes":[]}}' \
  "$(cat "$tmp/grow.json" 2>/dev/null)"
# the same trace with the lines git's looks made before: the same record
while read -r f; do
  [ -z "$f" ] || printf 's %s/docs/e.rs\no %s/docs/e.rs\nd %s/docs\ns %s/docs/none.md\n' "$groot" "$groot" "$groot" "$groot" >> "$f"
done <<<"$gfiles"
(cd "$gtree" && python3 -I "$top/tools/check_reads.py" reduce-row "$tmp/gshim" "$tmp/grow.line" "$tmp/grow.old.json")
cmp "$tmp/grow.json" "$tmp/grow.old.json"
check "shim, git: the record is the one made when git's own looks were written too" $?

# Python's import system lists each directory of sys.path it searches (issue
# #35151): that listing is not the row's, and the names it was asked for are
# (`imports`). In a tree of its own, under the real shim: `import` imports a
# sibling (which imports json), looks for a module that is not there through
# importlib, once the listing is cached, and imports a directory without
# __init__.py; the others do the same and list tools/ themselves.
ptree=$tmp/ptree
mkdir -p "$ptree/tools/spacedir" "$ptree/docs" || exit 1
printf 'import json\n' > "$ptree/tools/lib.py"
echo data > "$ptree/tools/spacedir/data.txt"
echo doc > "$ptree/docs/a.md"
cat > "$ptree/tools/run.py" <<'EOF'
import os, sys
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import lib, spacedir
import importlib.util
importlib.util.find_spec("absent")
os.path.isdir(HERE)
how = sys.argv[1]
if how == "listdir":
    os.listdir(HERE)
elif how == "stat-listdir":  # the two calls an import makes
    os.stat(HERE)
    os.listdir(HERE)
elif how == "scandir":
    list(os.scandir(HERE))
elif how == "glob":
    import glob
    glob.glob(HERE + "/*.py")
elif how == "pathlib":
    import pathlib
    list(pathlib.Path(HERE).iterdir())
elif how == "child":  # a fork has the parent's cached listing
    pid = os.fork()
    if pid == 0:
        importlib.util.find_spec("inchild")
        os._exit(0)
    os.waitpid(pid, 0)
EOF
git -C "$ptree" init -q && git -C "$ptree" add . && git -C "$ptree" -c user.name=t -c user.email=t@t commit -qm t || exit 1
pcommit=$(git -C "$ptree" rev-parse HEAD)
proot=$(cd "$ptree" && pwd -P)
mkdir "$tmp/prows" || exit 1
for how in import listdir stat-listdir scandir glob pathlib child; do
  mkdir "$tmp/ptrace-$how" || exit 1
  (cd "$ptree" && ROWTRACE_DIR="$tmp/ptrace-$how" ROWTRACE_ROOT="$proot" LD_PRELOAD="$tmp/rowtrace.so" \
    PYTHONDONTWRITEBYTECODE=1 python3 -I tools/run.py "$how")
  check "imports: the traced script runs ($how)" $?
  first=$(grep -lx "o $proot/tools/run.py" "$tmp/ptrace-$how"/* | head -1)
  printf '%s\tok\t%s\t-\tpython3\t-I\ttools/run.py\t%s\n' "$how" "${first##*/}" "$how" > "$tmp/prow.line"
  (cd "$ptree" && python3 -I "$top/tools/check_reads.py" reduce-row "$tmp/ptrace-$how" "$tmp/prow.line" "$tmp/prows/$how.json")
done
events=$(cat "$tmp/ptrace-import"/* | sed "s#$proot#ROOT#")
has "shim, imports: an import's listing is written as one" "i ROOT/tools" "$events"
hasnt "shim, imports: and not as the program's" "d ROOT/tools" "$events"
has "shim, imports: with the name it was made for" "n ROOT/tools/lib" "$events"
has "shim, imports: and a name looked for once the listing is cached, through importlib" "n ROOT/tools/absent" "$events"
events=$(cat "$tmp/ptrace-child"/* | sed "s#$proot#ROOT#")
has "shim, imports: a name a fork looks for in its parent's listing" "n ROOT/tools/inchild" "$events"
for how in listdir stat-listdir scandir glob pathlib; do
  has "shim, imports: a script's own listing is the program's ($how)" "d $proot/tools" "$(cat "$tmp/ptrace-$how"/*)"
done
# the record of these rows; `old` is what a record made before the field has
# for `import`: the directory listed, no `imports`
python3 -I - "$tmp/prows" "$pcommit" "$tmp/precord.json" <<'PY' || exit 1
import json, os, sys
d, commit, out = sys.argv[1:]
rows = {}
for n in sorted(os.listdir(d)):
    rows.update(json.load(open(os.path.join(d, n))))
old = dict(rows["import"], dirs=["tools"])
del old["imports"]
rows["old"] = old
json.dump({"commit": commit, "rows": rows}, open(out, "w"))
PY
rec=$(python3 -I -c '
import json, sys
for label, r in sorted(json.load(open(sys.argv[1]))["rows"].items()):
    print(label, "dirs", *r["dirs"])
    print(label, *("%s:%s" % (n, "tools/" + n in r.get("imports", [])) for n in ("absent", "json", "lib")))' "$tmp/precord.json")
has "reduce, imports: an import's listing is not a directory read" "import dirs" "$rec"
has "reduce, imports: the names looked for are in the record, found there or not" "import absent:True json:True lib:True" "$rec"
has "reduce, imports: a script's own listing of a directory it also imports from is a directory read" "listdir dirs tools" "$rec"
: > "$tmp/pstale"
# pplan <path>...: the rows a change of the paths reaches
pplan() {
  (cd "$ptree" && python3 -I "$top/tools/check_reads.py" plan "$tmp/precord.json" "$tmp/pstale" HEAD "$@")
}
out=$(pplan tools/notes.txt)
hasnt "plan, imports: a new file no import looks for does not reach a row that only imported there" "want import" "$out"
has "plan, imports: that row is answered for" "valid import" "$out"
for how in listdir stat-listdir scandir glob pathlib; do
  has "plan, imports: it reaches a row whose script lists the directory ($how)" "want $how" "$out"
done
has "plan, imports: a record without the field: the directory listed, reached as before" "want old" "$out"
for p in tools/json.py tools/json/__init__.py tools/json.abi3.so tools/absent.py tools/absent/sub/x.py; do
  has "plan, imports: a new sibling that gives an imported name reaches the row ($p)" "want import" "$(pplan "$p")"
done
for p in tools/json.txt tools/json_more.py tools/spacedir/more.txt docs/json.py; do
  hasnt "plan, imports: a new path that gives no imported name does not ($p)" "want import" "$(pplan "$p")"
done
has "plan, imports: a new __init__.py of a directory imported without one reaches the row" "want import" \
  "$(pplan tools/spacedir/__init__.py)"
mv "$ptree/tools/spacedir" "$tmp/spacedir" && git -C "$ptree" rm -rq --cached tools/spacedir || exit 1
has "plan, imports: a removed directory that was an imported name reaches the row" "want import" "$(pplan tools/spacedir/data.txt)"
mv "$tmp/spacedir" "$ptree/tools/spacedir" && git -C "$ptree" add . || exit 1
# check: an import is covered by the same name looked for, or by the
# directory listed; not by a selection that has neither
python3 -I - "$tmp/precord.json" "$tmp" <<'PY' || exit 1
import json, sys
rec = json.load(open(sys.argv[1]))
new, old = rec["rows"]["import"], rec["rows"]["old"]
for name, r in (("new", new), ("old", old), ("lost", dict(new, imports=[n for n in new["imports"] if n != "tools/json"]))):
    json.dump({"commit": rec["commit"], "rows": {"import": r}}, open("%s/psel-%s.json" % (sys.argv[2], name), "w"))
PY
pcheck() { (cd "$ptree" && python3 -I "$top/tools/check_reads.py" check "$tmp/psel-new.json" "$tmp/psel-$1.json"); }
pcheck new > /dev/null
check "check, imports: a record with imports against itself: exit 0" $?
pcheck old > /dev/null
check "check, imports: names covered by a selection that lists the directory: exit 0" $?
has "check, imports: a name the selection lost is not covered" \
  "row import looks for path tools/json (imports), not covered" "$(pcheck lost)"

# A process with threads (git refreshes its index on up to 20): 32 threads
# look at 2200 paths each, more lines together than the shim's table of
# written lines holds. The shim's state is under one lock, so the process
# ends and its file holds every path once. Without the lock the table's
# count lost increments, the table filled past its limit and the search for
# a free slot never ended: about one such process in 30 hung on a 64-core
# host (and eight rows of the nightly of 2026-12-24, in `git describe
# --dirty`). 30 processes here, so the old shim fails this most of the time
# and the locked one never.
cat > "$tmp/threads.c" <<'EOF'
#include <pthread.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/stat.h>
static int per;
static void *run(void *a) {
    long t = (long)a;
    char p[256];
    struct stat st;
    for (int i = 0; i < per; i++) {
        snprintf(p, sizeof p, "/nonexistent/a-long-directory-name-to-hash/and-another-one-below-it/t%ld/f%d", t, i);
        lstat(p, &st);
    }
    return 0;
}
int main(int c, char **v) {
    if (c != 3) return 2;
    int n = atoi(v[1]);
    pthread_t th[64];
    per = atoi(v[2]);
    if (n < 1 || n > 64) return 2;
    for (long i = 0; i < n; i++) pthread_create(&th[i], 0, run, (void *)i);
    for (int i = 0; i < n; i++) pthread_join(th[i], 0);
    return 0;
}
EOF
cc -O2 -o "$tmp/threads" "$tmp/threads.c" -lpthread
check "shim, threads: the threaded program builds" $?
# ROWTRACE_ROOT is set here, not inherited: when this self-test is a row of
# a recording run (the nightly) the outer run's root (the checkout and the
# cargo target directory) would leave /nonexistent unwritten.
hung=0
for i in $(seq 1 30); do
  rm -rf "$tmp/thr" && mkdir "$tmp/thr" || exit 1
  ROWTRACE_DIR="$tmp/thr" ROWTRACE_ROOT=/nonexistent LD_PRELOAD="$tmp/rowtrace.so" timeout 60 "$tmp/threads" 32 2200 || hung=$((hung + 1))
done
[ "$hung" = 0 ]
check "shim, threads: a process whose 32 threads look at more paths than the table holds ends, 30 times of 30 ($hung did not)" $?
has "shim, threads: its file holds each path once" "70400 70400" \
  "$(cat "$tmp/thr"/* | grep '^s /nonexistent/' | sort | uniq -c | awk '{ n++; t += $1 } END { print n + 0, t + 0 }')"

# A row's own trace directory (check.sh's run_row exports ROWTRACE_DIR in
# the row's shell): that shell's reads from then on, its subshells' and its
# children's land there, each line once per process; nothing is written
# while ROWTRACE_DIR is empty (check.sh outside the rows).
mkdir "$tmp/row" || exit 1
(cd "$tree" && ROWTRACE_DIR= ROWTRACE_ROOT="$root" LD_PRELOAD="$tmp/rowtrace.so" \
  bash -c 'x=$(<tools/a.sh); export ROWTRACE_DIR=$1; [ -f docs/b.md ]; [ -f docs/b.md ]; y=$([ -d data ]; echo); cat tools/c.py > /dev/null; git rev-parse HEAD > /dev/null' - "$tmp/row")
rowfiles=$(ls "$tmp/row")
events=$(cat "$tmp/row"/* 2>/dev/null | sed "s#$root#ROOT#")
own=$(grep -lx "s $root/docs/b.md" "$tmp/row"/* 2>/dev/null | head -1)
has "shim: the row's shell writes into the row's directory once ROWTRACE_DIR names it" "s ROOT/docs/b.md" "$events"
has "shim: a subshell of the row's shell writes there" "s ROOT/data" "$events"
has "shim: a child of the row's shell writes there" "o ROOT/tools/c.py" "$events"
has "shim: a file started on a change of directory names its program" "e $(command -v bash | xargs realpath)" "$(cat "$own" 2>/dev/null)"
hasnt "shim: nothing is written while ROWTRACE_DIR is empty" "o ROOT/tools/a.sh" "$events"
[ "$(grep -cx "s $root/docs/b.md" "$own" 2>/dev/null)" = 1 ]
check "shim: a line a process wrote is not written again" $?
# reduce-row: every file of the row's directory is the row's; its line names
# its shell (the file of the shell's own pid and start time)
shell=${own##*/}
printf 'R\tok\t%s\t-\tbash\n' "$shell" > "$tmp/row.line"
(cd "$tree" && python3 -I "$top/tools/check_reads.py" reduce-row "$tmp/row" "$tmp/row.line" "$tmp/rows.d.R.json")
check "reduce-row: the row's record is made" $?
# with the functions of the gate the row ran (run_row's file, issue #30781)
printf 'selftest_row\nno_board_env\nselftest_row\n' > "$tmp/row.fns"
(cd "$tree" && python3 -I "$top/tools/check_reads.py" reduce-row "$tmp/row" "$tmp/row.line" "$tmp/rows.d.F.json" "$tmp/row.fns" &&
  python3 -I "$top/tools/check_reads.py" reduce-row "$tmp/row" "$tmp/row.line" "$tmp/rows.d.G.json" "$tmp/row.nofns")
check "reduce-row: the record is made with a functions file, and when the file is not there" $?
fns=$(python3 -I -c '
import json, sys
for f in sys.argv[1:]:
    r = json.load(open(f))["R"]
    print(f.rsplit(".", 2)[1] + " " + (" ".join(r["fns"]) if "fns" in r else "none"))' "$tmp/rows.d.F.json" "$tmp/rows.d.G.json")
has "reduce-row: the functions the row ran, once each, sorted" "F no_board_env selftest_row" "$fns"
has "reduce-row: no functions file, no functions in the record" "G none" "$fns"
printf '{"commit": "x", "rows": {"A": {"files": [], "fns": ["b", "a"]}, "B": {"files": []}, "C": {"files": [], "fns": []}}}' > "$tmp/fns.json"
fns=$(python3 -I "$top/tools/check_reads.py" fns "$tmp/fns.json")
[ "$fns" = "$(printf 'A\tb a\nC\t')" ]
check "fns: a line for each row that has functions, an empty list too; none for a row without" $?
printf 'S\tfail\t%s\t-\tbash\n' "$shell" > "$tmp/row.fail"
(cd "$tree" && python3 -I "$top/tools/check_reads.py" reduce-row "$tmp/row" "$tmp/row.fail" "$tmp/rows.d.S.json")
mkdir "$tmp/rows.d" && mv "$tmp/rows.d.R.json" "$tmp/rows.d/R.json" && mv "$tmp/rows.d.S.json" "$tmp/rows.d/S.json" || exit 1
printf '{"T": {"files": ["docs/a.md"], "dirs": [], "probes": [], "git": [], "ls_names": [], "ls_contents": []}}' > "$tmp/rows.d/T.json"
# a run that ended every row merges in check.sh's own summary: the shell has
# the run's YAKOGL_CHECK_READS_PRELOADED and _OWNER, and the rows directory is
# the run's. A cancelled nightly is merged by the workflow's own step, with
# neither.
mkdir -p "$tmp/run" && ln -s "$tmp/rows.d" "$tmp/run/rows" || exit 1
(cd "$tree" && YAKOGL_CHECK_READS_PRELOADED="$tmp/run" YAKOGL_CHECK_READS_OWNER=1 \
  python3 -I "$top/tools/check_reads.py" merge "$tmp/rows.d" "$commit" "$tmp/merged.json" > /dev/null)
check "merge: the record is made from the rows' records of a run that ended every row" $?
printf '{"commit": "stale", "rows": {}}' > "$tmp/cancelled.json"
out=$(cd "$tree" && env -u YAKOGL_CHECK_READS_PRELOADED -u YAKOGL_CHECK_READS_OWNER GITHUB_RUN_ID=4242 GITHUB_WORKFLOW=gate \
  GITHUB_EVENT_NAME=schedule python3 -I "$top/tools/check_reads.py" merge "$tmp/rows.d" "$commit" "$tmp/cancelled.json" 2>&1)
rc=$?
check "merge: a cancelled nightly's rows (the workflow's own merge, no run of check.sh) are refused: exit $rc" $((rc == 0))
grep -q 'merge refused: run 4242 of gate (schedule)' <<<"$out"
check "merge: the refusal names the run" $?
[ ! -e "$tmp/cancelled.json" ]
check "merge: a refused run leaves no record (a stale one is removed)" $?
(cd "$tree" && YAKOGL_CHECK_READS_PRELOADED="$tmp/other" YAKOGL_CHECK_READS_OWNER=1 \
  python3 -I "$top/tools/check_reads.py" merge "$tmp/rows.d" "$commit" "$tmp/other.json" > /dev/null 2>&1)
check "merge: rows that are not the run's own (another recording directory) are refused" $((! $? ))
[ ! -e "$tmp/other.json" ]
check "merge: and leave no record" $?
rec=$(python3 -I -c '
import json, sys
r = json.load(open(sys.argv[1]))
print("commit " + r["commit"])
for label, v in sorted(r["rows"].items()):
    for k in sorted(v):
        print(label + " " + k + " " + " ".join(x or "." for x in v[k]))' "$tmp/merged.json")
has "merge: the record names its commit" "commit $commit" "$rec"
has "reduce-row: the files of the row's processes, its shell's builtins, subshells and children" \
  "R files docs/b.md tools/c.py" "$rec"
has "reduce-row: a directory a subshell tested is not a listing" "R dirs " "$rec"
hasnt "reduce-row: a row that failed has no record" "S files " "$rec"
has "merge: every row's record, each from its own file" "T files docs/a.md" "$rec"

# fold: the record of a run that was cut, from its rows that ended and the
# record before it. Main's change between the two commits edits
# docs/read.md and adds data/new.txt.
ftree=$tmp/fold-tree
mkdir -p "$ftree/docs" "$ftree/data" "$ftree/other" || exit 1
for f in docs/read.md docs/same.md data/one.txt other/one.txt other/two.txt; do echo "$f" > "$ftree/$f"; done
echo build/ > "$ftree/.gitignore"
fgit() { git -C "$ftree" -c user.name=t -c user.email=t@t "$@"; }
fgit init -q && fgit add . && fgit commit -qm old || exit 1
fold_old=$(fgit rev-parse HEAD)
echo edited >> "$ftree/docs/read.md" && echo new > "$ftree/data/new.txt" && fgit add . && fgit commit -qm new || exit 1
fold_new=$(fgit rev-parse HEAD)
# the previous record; in the run at the new commit `passed` passed,
# `failed` failed, `gap` was a gap, `untrusted` passed with no record, and
# the others did not end
python3 -I - "$tmp" "$fold_old" <<'PY' || exit 1
import json, os, sys
tmp, commit = sys.argv[1:]
def r(**k):
    return {**{n: [] for n in ("files", "dirs", "probes", "git", "ls_names", "ls_contents")}, **k}
same = r(files=["docs/same.md"])
rows = {l: same for l in ("passed", "failed", "gap", "untrusted", "redefined", "gone")}
rows.update({"unreached": r(files=["docs/same.md"], dirs=["other"], fns=["f"]), "file-changed": r(files=["docs/read.md"]),
             "dir-grew": r(dirs=["data"]), "looked-for": r(probes=["data/new.txt"])})
def write(name, commit):
    with open(os.path.join(tmp, name), "w") as f:
        json.dump({"commit": commit, "rows": rows}, f)
write("fold-prev.json", commit)
write("fold-absent.json", "0" * 40)
d = os.path.join(tmp, "fold-rows")
os.mkdir(d)
for n, (label, verdict, rec) in enumerate((("passed", "ok", {"passed": r(files=["other/one.txt"])}), ("failed", "fail", {}),
                                           ("gap", "gap", {}), ("untrusted", "ok", {})), 1):
    with open(os.path.join(d, str(n)), "w") as f:
        f.write("%s\t%s\t1.1\t-\tbash\n" % (label, verdict))
    with open(os.path.join(d, "%d.json" % n), "w") as f:
        json.dump(rec, f)
PY
echo '{"commit": ' > "$tmp/fold-broken.json"
printf 'redefined\ngone\n' > "$tmp/fold-stale"
# fold_rows <previous record> <commit> [<stale file>]: the folded record's
# marks and rows, a line each
fold_rows() {
  rm -f "$tmp/folded.json"
  (cd "$ftree" && python3 -I "$top/tools/check_reads.py" fold "$1" "$tmp/fold-rows" "$2" "$tmp/folded.json" "${@:3}") > "$tmp/fold.log" || return 1
  python3 -I -c '
import json, sys
r = json.load(open(sys.argv[1]))
print("commit %s folded %s" % (r["commit"], r.get("folded")))
for label, v in sorted(r["rows"].items()):
    print(label + ": " + " ".join(v["files"] + v["dirs"] + v["probes"] + v.get("fns", [])))' "$tmp/folded.json"
}
out=$(fold_rows "$tmp/fold-prev.json" "$fold_new" "$tmp/fold-stale")
check "fold: a cut run and the previous record make a record" $?
has "fold: it is of the new commit alone, and marked as folded" "commit $fold_new folded True" "$out"
has "fold: a row that passed in this run has its new reads" "passed: other/one.txt" "$out"
hasnt "fold: a row that failed in this run is dropped" "failed: docs/same.md" "$out"
hasnt "fold: a row that was a gap in this run is dropped" "gap: docs/same.md" "$out"
hasnt "fold: a row that passed with a trace that cannot be trusted is dropped" "untrusted: docs/same.md" "$out"
has "fold: a row that did not end and that the change does not reach is kept, its functions too" "unreached: docs/same.md other f" "$out"
hasnt "fold: a row that did not end and read a changed file is dropped" "file-changed: docs/read.md" "$out"
hasnt "fold: a row that did not end and listed a directory that gained a file is dropped" "dir-grew: data" "$out"
hasnt "fold: a row that did not end and looked for a path that is there now is dropped" "looked-for: data/new.txt" "$out"
hasnt "fold: a row that did not end and whose definition changed is dropped" "redefined: docs/same.md" "$out"
hasnt "fold: a label that is gone is dropped" "gone: docs/same.md" "$out"
# plan on the folded record, a change after it of the kept row's file and
# of the new row's
cp "$tmp/folded.json" "$tmp/folded-plan.json" || exit 1
: > "$tmp/fold-none"
fold_plan() { (cd "$ftree" && python3 -I "$top/tools/check_reads.py" plan "$tmp/folded-plan.json" "$tmp/fold-none" HEAD "$@"); }
[ "$(fold_plan docs/same.md)" = "$(printf 'valid passed\nwant unreached\nvalid unreached')" ]
check "fold, plan: a kept row and a new one answer, a change of the kept row's file reaches it alone" $?
[ "$(fold_plan other/one.txt)" = "$(printf 'want passed\nvalid passed\nvalid unreached')" ]
check "fold, plan: a change of what the row read in this run reaches it by its new reads" $?
[ "$(fold_plan docs/read.md)" = "$(printf 'valid passed\nvalid unreached')" ]
check "fold, plan: a change neither reads reaches neither (a dropped row has no record: it runs)" $?
# only this run's rows
alone=$(printf 'commit %s folded True\npassed: other/one.txt' "$fold_new")
[ "$(fold_rows "$tmp/fold-prev.json" "$fold_new")" = "$alone" ]
check "fold: no list of changed definitions: no previous row is kept" $?
[ "$(fold_rows "$tmp/fold-prev.json" "$fold_new" "$tmp/fold-no-such-list")" = "$alone" ]
check "fold: a list of changed definitions that is not there: no previous row is kept" $?
[ "$(fold_rows "$tmp/fold-no-such.json" "$fold_new" "$tmp/fold-stale")" = "$alone" ]
check "fold: no previous record: this run's rows only" $?
[ "$(fold_rows "$tmp/fold-broken.json" "$fold_new" "$tmp/fold-stale")" = "$alone" ]
check "fold: a previous record that cannot be read: this run's rows only" $?
[ "$(fold_rows "$tmp/fold-absent.json" "$fold_new" "$tmp/fold-stale")" = "$alone" ]
check "fold: a previous record whose commit is not in the clone: this run's rows only" $?
# the change is taken between the two commits, not to the work tree: a file
# main removed changes its directory's listing though a copy lies there
fgit rm -q --cached other/one.txt && fgit commit -qm removed || exit 1
out=$(fold_rows "$tmp/fold-prev.json" "$(fgit rev-parse HEAD)" "$tmp/fold-stale")
hasnt "fold: a file removed from a listed directory drops the row, though a copy lies in the work tree" "unreached: docs/same.md other f" "$out"
fgit reset -q --hard "$fold_new" && fgit rm -qr other && fgit commit -qm gone || exit 1
out=$(fold_rows "$tmp/fold-prev.json" "$(fgit rev-parse HEAD)" "$tmp/fold-stale")
hasnt "fold: a listed directory that is gone drops the row" "unreached: docs/same.md other f" "$out"
# a .gitignore that changed: the old one hid paths from the recorded probes
fgit reset -q --hard "$fold_new" && : > "$ftree/.gitignore" && fgit commit -qam ignore || exit 1
fold_ignore=$(fgit rev-parse HEAD)
[ "$(fold_rows "$tmp/fold-prev.json" "$fold_ignore" "$tmp/fold-stale")" = "${alone/$fold_new/$fold_ignore}" ]
check "fold: a changed .gitignore: no previous row is kept" $?
(cd "$ftree" && python3 -I "$top/tools/check_reads.py" fold "$tmp/fold-prev.json" "$tmp/fold-rows" "$(printf '0%.0s' {1..40})" "$tmp/fold-bad.json" "$tmp/fold-stale") > /dev/null 2>&1
[ $? -ne 0 ] && [ ! -e "$tmp/fold-bad.json" ]
check "fold: a new commit that is not in the clone is refused, no record is written" $?

# A row's own cargo (issue #35151, proposals A and B). Cargo opens every
# manifest of the workspace for any build, and a file that build scripts
# include is read by every build: a pull request that edited five manifests
# and one such file reached 1786 rows, with the same units and the same
# build-script outputs for every feature set that was not the Mali's. So
# the manifests and the paths only the row's cargo touched, and the files
# only build scripts read, are `cargo` in the record, and plan compares
# what cargo makes of them at the base and in the work tree. A small
# workspace: package a (a build script that includes a/cfg.rs, a test, the
# features x and y, the workspace's lints) depends on b; c is a member
# nothing depends on.
ws=$tmp/ws
mkdir -p "$ws/a/src" "$ws/a/tests" "$ws/b/src" "$ws/c/src" "$ws/tools" || exit 1
printf '[workspace]\nmembers = ["a", "b", "c"]\nresolver = "2"\n\n[workspace.lints.rust]\nunused_variables = "warn"\n' > "$ws/Cargo.toml"
printf '[package]\nname = "a"\nversion = "0.1.0"\nedition = "2021"\n\n[dependencies]\nb = { path = "../b" }\n\n[features]\nx = ["b/fast"]\ny = []\n\n[lints]\nworkspace = true\n' > "$ws/a/Cargo.toml"
printf '[package]\nname = "b"\nversion = "0.1.0"\nedition = "2021"\n\n[features]\nfast = []\nslow = []\n' > "$ws/b/Cargo.toml"
printf '[package]\nname = "c"\nversion = "0.1.0"\nedition = "2021"\n\n[features]\nz = []\n' > "$ws/c/Cargo.toml"
printf 'version = 4\n\n[[package]]\nname = "a"\nversion = "0.1.0"\ndependencies = [\n "b",\n]\n\n[[package]]\nname = "b"\nversion = "0.1.0"\n\n[[package]]\nname = "c"\nversion = "0.1.0"\n' > "$ws/Cargo.lock"
printf 'include!("cfg.rs");\nfn main() {\n    println!("cargo:rerun-if-changed=cfg.rs");\n    println!("cargo::rustc-check-cfg=cfg(on)");\n    emit();\n}\n' > "$ws/a/build.rs"
printf 'const ON: bool = false;\nfn emit() {\n    if ON {\n        println!("cargo:rustc-cfg=on");\n    }\n}\n' > "$ws/a/cfg.rs"
printf 'pub fn f() -> u32 {\n    b::g()\n}\n' > "$ws/a/src/lib.rs"
printf '#[test]\nfn t() {\n    assert_eq!(a::f(), 1);\n}\n' > "$ws/a/tests/t.rs"
printf 'pub fn g() -> u32 {\n    1\n}\n' > "$ws/b/src/lib.rs"
printf 'pub fn h() {}\n' > "$ws/c/src/lib.rs"
printf 'grep -c features c/Cargo.toml\n' > "$ws/tools/s.sh"
printf 'build/\ntarget/\n' > "$ws/.gitignore"
wgit() { git -C "$ws" -c user.name=t -c user.email=t@t "$@"; }
wgit init -q && wgit add . && wgit commit -qm t || exit 1
wsroot=$(cd "$ws" && pwd -P)
# The trace of four rows. CT: cargo_test of the test of a. Its cargo opens
# the manifests and the lock file and looks for targets that are not there;
# the compiler, started through a wrapper as the gate's is, and the build
# script read a/build.rs and a/cfg.rs. TB: the same, and its test binary
# reads a/Cargo.toml and a/cfg.rs itself and starts a cargo that opens
# c/Cargo.toml. SC: a script that reads c/Cargo.toml. EN: cargo_test with
# an environment of its own.
wtr=$tmp/ws-trace
mkdir -p "$wtr" "$tmp/ws-units" || exit 1
ws_cargo() { # <file> <parent>: the row's cargo
  { printf 'P %s\ne /usr/bin/rustup\ne /usr/lib/rust/bin/cargo\n' "$2"
    for f in Cargo.toml Cargo.lock a/Cargo.toml b/Cargo.toml c/Cargo.toml; do printf 'o %s/%s\n' "$wsroot" "$f"; done
    printf 's %s/a/src/main.rs\ns %s/c/build.rs\ns %s/a/README.md\nd %s/a/tests\ns %s/a/build.rs\n' \
      "$wsroot" "$wsroot" "$wsroot" "$wsroot" "$wsroot"; } > "$wtr/$1"
}
ws_build() { # <first process number> <cargo's file>: the wrapper, the compiler and the build script under that cargo
  printf 'P %s\ne /usr/bin/env\ne /usr/bin/python3.14\n' "$2" > "$wtr/$1.7"
  printf 'P %s.7\ne /usr/lib/rust/bin/rustc\no %s/a/build.rs\no %s/a/cfg.rs\no %s/a/src/lib.rs\n' "$1" "$wsroot" "$wsroot" "$wsroot" > "$wtr/$(($1 + 1)).8"
  printf 'P %s\ne %s/ws-units/build/a-0123456789abcdef/build-script-build\ns %s/a/cfg.rs\n' "$2" "$tmp" "$wsroot" > "$wtr/$(($1 + 2)).9"
}
printf 'P 1.1\n' > "$wtr/300.5"
ws_cargo 301.6 300.5
ws_build 302 301.6
printf 'P 300.5\ne %s/ws-units/deps/t-0123456789abcdef\n' "$tmp" > "$wtr/305.1"
printf 'P 1.1\n' > "$wtr/320.5"
ws_cargo 321.6 320.5
ws_build 322 321.6
printf 'P 320.5\ne %s/ws-units/deps/t-0123456789abcdef\no %s/a/Cargo.toml\no %s/a/cfg.rs\n' "$tmp" "$wsroot" "$wsroot" > "$wtr/325.1"
printf 'P 325.1\ne /usr/lib/rust/bin/cargo\no %s/c/Cargo.toml\ns %s/c/src/main.rs\n' "$wsroot" "$wsroot" > "$wtr/326.2"
printf 'P 1.1\no %s/tools/s.sh\no %s/c/Cargo.toml\n' "$wsroot" "$wsroot" > "$wtr/330.5"
printf 'P 1.1\n' > "$wtr/340.5"
ws_cargo 341.6 340.5
printf 'a: a/src/lib.rs\n' > "$tmp/ws-units/a.d"
printf 'b: b/src/lib.rs\n' > "$tmp/ws-units/b.d"
printf 't: a/tests/t.rs\n' > "$tmp/ws-units/t.d"
printf 'build_script_build: a/build.rs a/cfg.rs\n' > "$tmp/ws-units/build_script_build-0123456789abcdef.d"
printf 'cargo:rerun-if-changed=%s/a/cfg.rs\n' "$wsroot" > "$tmp/ws-units/output"
for f in a.d b.d t.d build_script_build-0123456789abcdef.d; do printf 'd %s/ws-units/%s\n' "$tmp" "$f"; done > "$tmp/ws-units/deps"
printf 'b %s/ws-units/output\n' "$tmp" >> "$tmp/ws-units/deps"
{
  printf 'CT\tok\t300.5\t%s\tcargo_test\t--no-fail-fast\t-p\ta\t--features\tx\t--test\tt\tsome_filter\t--\t--nocapture\n' "$tmp/ws-units/deps"
  printf 'TB\tok\t320.5\t%s\tcargo_test\t--libtest\t--no-fail-fast\t-p\ta\t--test\tt\n' "$tmp/ws-units/deps"
  printf 'SC\tok\t330.5\t-\tbash\ttools/s.sh\n'
  printf 'EN\tok\t340.5\t%s\tcargo_test\tenv\tX=1\t--no-fail-fast\t-p\ta\n' "$tmp/ws-units/deps"
} > "$tmp/ws-rows.tsv"
wcommit=$(wgit rev-parse HEAD)
(cd "$ws" && python3 -I "$top/tools/check_reads.py" reduce "$wtr" "$tmp/ws-rows.tsv" "$wcommit" "$tmp/ws-record.json")
check "cargo, reduce: the record of the workspace's rows is made" $?
ws_print() { # <record>: a line for each list of each row, those of its cargo as cargo.<name>
  python3 -I -c '
import json, sys
for label, v in sorted(json.load(open(sys.argv[1]))["rows"].items()):
    for k in sorted(v):
        for n, w in sorted(v[k].items()) if k == "cargo" else [("", v[k])]:
            print(label + " " + k + ("." + n if n else "") + " " + " ".join(x or "." for x in w))' "$1"
}
rec=$(ws_print "$tmp/ws-record.json")
has "cargo, reduce: the row's cargo arguments, cargo_test's own words, the filter and the harness's left out" \
  "CT cargo.args -p a --features x --test t" "$rec"
has "cargo, reduce: the manifests and the lock file only the row's cargo opened are its cargo's" \
  "CT cargo.manifests Cargo.lock Cargo.toml a/Cargo.toml b/Cargo.toml c/Cargo.toml" "$rec"
has "cargo, reduce: and no ordinary read; nor are the files only the compiler of a build script and the script read" \
  "CT files a/src/lib.rs a/tests/t.rs b/src/lib.rs" "$rec"
has "cargo, reduce: the files only build scripts read: the script and what it includes" "CT cargo.build a/build.rs a/cfg.rs" "$rec"
has "cargo, reduce: the paths only the row's cargo looked for to find targets" "CT cargo.probes a/src/main.rs c/build.rs" "$rec"
has "cargo, reduce: any other path cargo looked for is an ordinary probe (a README is no target)" "CT probes a/README.md" "$rec"
has "cargo, reduce: a manifest and a build script's input the test binary read too are ordinary reads, and so is a manifest a cargo the binary started opened" \
  "TB files a/Cargo.toml a/cfg.rs a/src/lib.rs a/tests/t.rs b/src/lib.rs c/Cargo.toml" "$rec"
has "cargo, reduce: such a manifest is not among the cargo's" "TB cargo.manifests Cargo.lock Cargo.toml b/Cargo.toml" "$rec"
has "cargo, reduce: nor such a file among those only build scripts read" "TB cargo.build a/build.rs" "$rec"
has "cargo, reduce: a path the binary's cargo looked for is an ordinary probe" "TB probes a/README.md c/src/main.rs" "$rec"
has "cargo, reduce: a manifest a script reads is an ordinary read" "SC files c/Cargo.toml tools/s.sh" "$rec"
grep -q '^SC cargo' <<<"$rec"
check "cargo, reduce: a row that is no cargo_test has no cargo in its record" $((!$?))
has "cargo, reduce: cargo_test with an environment of its own: the manifests are ordinary reads, as before" \
  "EN files Cargo.lock Cargo.toml a/Cargo.toml a/build.rs a/cfg.rs a/src/lib.rs a/tests/t.rs b/Cargo.toml b/src/lib.rs c/Cargo.toml" "$rec"
grep -q '^EN cargo' <<<"$rec"
check "cargo, reduce: and it has no cargo in its record" $((!$?))
# every_declared_test <target> <features> is cargo_test of that target
got=$(python3 -I -c '
import sys
sys.path.insert(0, sys.argv[1])
import check_reads
print(check_reads.cargo_words(["every_declared_test", "t", "x,y"]), check_reads.cargo_words(["cargo_test", "--target-dir", "d"]),
      check_reads.cargo_words(["bash", "tools/s.sh"]))' "$top/tools")
has "cargo, reduce: every_declared_test's arguments; none for an option that moves the build, nor for another command" \
  "['--no-default-features', '--features', 'x,y', '--test', 't'] None None" "$got"
# The record plan is asked with: the rows above; OLD, a record made before
# the field (the manifests and the build script's files are its reads); BAD,
# whose cargo arguments name a feature a has not.
python3 -I -c '
import json, sys
r = json.load(open(sys.argv[1]))
ct = r["rows"]["CT"]
r["rows"]["OLD"] = {k: v for k, v in ct.items() if k != "cargo"}
r["rows"]["OLD"]["files"] = sorted(ct["files"] + ct["cargo"]["manifests"] + ct["cargo"]["build"])
r["rows"]["OLD"]["probes"] = sorted(ct["probes"] + ct["cargo"]["probes"])
r["rows"]["BAD"] = dict(ct, cargo=dict(ct["cargo"], args=["-p", "a", "--features", "no-such-feature", "--test", "t"]))
json.dump(r, open(sys.argv[1], "w"))' "$tmp/ws-record.json" || exit 1
: > "$tmp/ws-stale"
# ws_plan <path>...: plan of the work tree's change against HEAD. The unit
# graph is an unstable option of cargo, which plan itself makes a stable
# toolchain take: run without RUSTC_BOOTSTRAP, so that the cases show it.
ws_plan() {
  (cd "$ws" && env -u RUSTC_BOOTSTRAP python3 -I "$top/tools/check_reads.py" plan "$tmp/ws-record.json" "$tmp/ws-stale" HEAD "$@" 2> "$tmp/ws-plan.err")
}
ws_reset() { wgit reset -q --hard && wgit clean -qfd; }
if command -v cargo > /dev/null 2>&1; then
  printf 'w = []\n' >> "$ws/c/Cargo.toml"
  out=$(ws_plan c/Cargo.toml)
  hasnt "cargo, plan: a manifest edit that leaves a row's unit graph alone does not reach it" "want CT" "$out"
  has "cargo, plan: a manifest a script reads still reaches it" "want SC" "$out"
  has "cargo, plan: a manifest a cargo the test binary started opened still reaches the row" "want TB" "$out"
  has "cargo, plan: a record without the field reaches the row as before" "want OLD" "$out"
  has "cargo, plan: an error in the comparison (cargo refuses the row's arguments) reaches the row" "want BAD" "$out"
  grep -q 'not compared: .*no-such-feature' "$tmp/ws-plan.err"
  check "cargo, plan: it says why a row was not compared" $?
  grep -qE '^cargo 2 1 [0-9.]+$' <<<"$out"
  check "cargo, plan: it counts the rows only their cargo could reach, those whose build is the same, and the seconds" $?
  [ -z "$(ls "$ws/build/check" 2>/dev/null)" ] && [ -z "$(wgit status --porcelain -- . ':!c/Cargo.toml')" ]
  check "cargo, plan: the comparison leaves nothing in the checkout" $?
  # RUSTC_BOOTSTRAP is for the unit-graph calls' cargo alone: a cargo and a
  # rustc that write down what each call of a plan was given, then run the
  # real ones. A comment in a build script's file, so that plan builds and
  # runs the scripts too.
  mkdir -p "$tmp/seen" || exit 1
  printf '#!/bin/sh\nprintf "%%s %%s\\n" "${RUSTC_BOOTSTRAP-unset}" "$*" >> "%s/cargo.log"\nexec "%s" "$@"\n' \
    "$tmp/seen" "$(command -v cargo)" > "$tmp/seen/cargo"
  printf '#!/bin/sh\nprintf "%%s\\n" "${RUSTC_BOOTSTRAP-unset}" >> "%s/rustc.log"\nexec "%s" "$@"\n' \
    "$tmp/seen" "$(command -v rustc)" > "$tmp/seen/rustc"
  chmod +x "$tmp/seen/cargo" "$tmp/seen/rustc" || exit 1
  ws_reset
  printf '// a comment\n' >> "$ws/a/cfg.rs"
  out=$(PATH="$tmp/seen:$PATH" RUSTC="$tmp/seen/rustc" ws_plan a/cfg.rs)
  hasnt "cargo, plan: a build script's file whose edit leaves its output alone does not reach the row" "want CT" "$out"
  grep -q -- '--unit-graph' "$tmp/seen/cargo.log" && ! grep -- '--unit-graph' "$tmp/seen/cargo.log" | grep -qv '^1 '
  check "cargo, plan: every unit-graph call carries RUSTC_BOOTSTRAP=1" $?
  grep -q -- '--message-format=json' "$tmp/seen/cargo.log" && ! grep -v -- '--unit-graph' "$tmp/seen/cargo.log" | grep -qv '^unset '
  check "cargo, plan: no call that builds or runs a build script carries it" $?
  grep -qx unset "$tmp/seen/rustc.log" && ! grep -qvx unset "$tmp/seen/rustc.log"
  check "cargo, plan: nor does any call of the compiler, the graph calls' own included" $?
  ws_reset
  # a toolchain that refuses the unstable option: a cargo that says what a
  # stable one says, first in PATH
  mkdir -p "$tmp/stable" || exit 1
  printf '#!/bin/sh\necho "error: the \\`-Z\\` flag is only accepted on the nightly channel of Cargo, but this is the \\`stable\\` channel" >&2\nexit 101\n' > "$tmp/stable/cargo"
  chmod +x "$tmp/stable/cargo" || exit 1
  out=$(PATH="$tmp/stable:$PATH" ws_plan c/Cargo.toml)
  has "cargo, plan: an unstable option the toolchain refuses reaches the row" "want CT" "$out"
  grep -q 'not compared: .*only accepted on the nightly channel' "$tmp/ws-plan.err"
  check "cargo, plan: and it says that the toolchain refused" $?
  # An error that is none of the comparison's own (CompareError): cargo's
  # unit graph in a shape the code does not know, a dependency with no
  # `index` (the format is unstable). The row is reached, the plan goes on
  # to its end, and every `valid` of a reached row has its `want`.
  mkdir -p "$tmp/odd" || exit 1
  cat > "$tmp/odd/cargo" <<'ODD'
#!/bin/sh
echo '{"version":1,"units":[{"pkg_id":"path+file:///x#a@0.1.0","target":{"kind":["test"],"name":"t"},"mode":"test","dependencies":[{"extern_crate_name":"a"}]}],"roots":[0]}'
ODD
  chmod +x "$tmp/odd/cargo" || exit 1
  out=$(PATH="$tmp/odd:$PATH" ws_plan c/Cargo.toml)
  check "cargo, plan: a unit graph of an unknown shape does not end the plan: exit 0" $?
  has "cargo, plan: and it reaches the row" "want CT" "$out"
  [ "$(grep -xF -e 'want CT' -e 'valid CT' <<<"$out" | tr '\n' ' ')" = "want CT valid CT " ]
  check "cargo, plan: the row's valid is written, after its want" $?
  has "cargo, plan: the rows after it are answered" "valid TB" "$out"
  grep -q "not compared: KeyError: 'index'" "$tmp/ws-plan.err"
  check "cargo, plan: it names the error the row was not compared for" $?
  [ -z "$(ls "$ws/build/check" 2>/dev/null)" ]
  check "cargo, plan: an error leaves nothing in the checkout either" $?
  # A record whose `cargo` is not what reduce writes: arguments that are
  # no list of words (ARG, AR2), lists that are no lists (LST).
  python3 -I -c '
import json, sys
r = json.load(open(sys.argv[1]))
ct = r["rows"]["CT"]
r["rows"] = {"CT": ct,
             "ARG": dict(ct, cargo=dict(ct["cargo"], args=5)),
             "AR2": dict(ct, cargo=dict(ct["cargo"], args=[["-p"], {"a": 1}])),
             "LST": dict(ct, cargo=dict(ct["cargo"], manifests=5, build=7, probes=None))}
json.dump(r, open(sys.argv[2], "w"))' "$tmp/ws-record.json" "$tmp/ws-odd.json" || exit 1
  out=$(cd "$ws" && env -u RUSTC_BOOTSTRAP python3 -I "$top/tools/check_reads.py" plan "$tmp/ws-odd.json" "$tmp/ws-stale" HEAD c/Cargo.toml 2> "$tmp/ws-plan.err")
  check "cargo, plan: a record whose cargo cannot be read does not end the plan: exit 0" $?
  has "cargo, plan: cargo arguments that are no list reach the row" "want ARG" "$out"
  has "cargo, plan: so do arguments that are no words" "want AR2" "$out"
  has "cargo, plan: and lists of the record that are no lists" "want LST" "$out"
  hasnt "cargo, plan: the row beside them is compared as before, and not reached" "want CT" "$out"
  has "cargo, plan: and answered" "valid CT" "$out"
  ws_reset
  sed -i 's|^b = { path = "../b" }$|b = { path = "../b", features = ["slow"] }|' "$ws/a/Cargo.toml"
  out=$(ws_plan a/Cargo.toml)
  has "cargo, plan: a changed dependency feature reaches the row" "want CT" "$out"
  grep -q 'reached by their cargo: the unit graph' "$tmp/ws-plan.err"
  check "cargo, plan: by the unit graph" $?
  ws_reset
  sed -i 's|^unused_variables = "warn"$|unused_variables = "deny"|' "$ws/Cargo.toml"
  out=$(ws_plan Cargo.toml)
  has "cargo, plan: a changed lint reaches the row" "want CT" "$out"
  grep -q 'reached by their cargo: Cargo.toml, outside its dependencies' "$tmp/ws-plan.err"
  check "cargo, plan: by the manifest's text outside what the unit graph answers for" $?
  ws_reset
  sed -i '/^y = \[\]$/d' "$ws/a/Cargo.toml"
  out=$(ws_plan a/Cargo.toml)
  has "cargo, plan: a removed feature name reaches the row (the unit graph is the same: the row does not ask for it)" "want CT" "$out"
  grep -q 'reached by their cargo: a/Cargo.toml, outside its dependencies' "$tmp/ws-plan.err"
  check "cargo, plan: by the manifest's feature names" $?
  ws_reset
  sed -i 's|^version = "0.1.0"$|version = "0.2.0"|' "$ws/c/Cargo.toml"
  sed -i '/^name = "c"$/{n;s|0.1.0|0.2.0|}' "$ws/Cargo.lock"
  out=$(ws_plan c/Cargo.toml Cargo.lock)
  hasnt "cargo, plan: a lock entry of a package outside the row's build does not reach it" "want CT" "$out"
  has "cargo, plan: it reaches the row whose record has no cargo" "want OLD" "$out"
  ws_reset
  printf 'fn main() {}\n' > "$ws/c/build.rs"
  out=$(ws_plan c/build.rs)
  hasnt "cargo, plan: an added build script of a package outside the row's build does not reach it, though cargo looked for it" "want CT" "$out"
  has "cargo, plan: the row whose record has no cargo looked for it and is reached" "want OLD" "$out"
  ws_reset
  printf 'fn main() {}\n' > "$ws/a/src/main.rs"
  out=$(ws_plan a/src/main.rs)
  has "cargo, plan: an added target of the row's package, which cargo looked for, reaches it" "want CT" "$out"
  ws_reset
  printf '// a comment\n' >> "$ws/a/cfg.rs"
  out=$(ws_plan a/cfg.rs)
  hasnt "cargo, plan: a build script with the same output reaches no dependant" "want CT" "$out"
  has "cargo, plan: a row whose test binary read the build script's file is reached" "want TB" "$out"
  has "cargo, plan: so is the row whose record has no cargo" "want OLD" "$out"
  ws_reset
  sed -i 's|^const ON: bool = false;$|const ON: bool = true;|' "$ws/a/cfg.rs"
  out=$(ws_plan a/cfg.rs)
  has "cargo, plan: a build script with a changed rustc-cfg reaches the row" "want CT" "$out"
  grep -q 'reached by their cargo: the build script of ' "$tmp/ws-plan.err"
  check "cargo, plan: by the build script's output" $?
  ws_reset
fi
# fold keeps the field, and asks cargo nothing: a row with a cargo that
# main's change touches there is not kept (the next run records it).
mkdir "$tmp/ws-fold-rows" || exit 1
ws_folded() { # <commit>: the rows of the record folded from the one above and a run that ended no row
  (cd "$ws" && python3 -I "$top/tools/check_reads.py" fold "$tmp/ws-record.json" "$tmp/ws-fold-rows" "$1" "$tmp/ws-folded.json" "$tmp/ws-stale") > /dev/null &&
    ws_print "$tmp/ws-folded.json"
}
printf 'more\n' >> "$ws/tools/s.sh" && wgit commit -qam script || exit 1
out=$(ws_folded "$(wgit rev-parse HEAD)")
has "cargo, fold: a kept row keeps its cargo" "CT cargo.manifests Cargo.lock Cargo.toml a/Cargo.toml b/Cargo.toml c/Cargo.toml" "$out"
printf 'w = []\n' >> "$ws/c/Cargo.toml" && wgit commit -qam manifest || exit 1
out=$(ws_folded "$(wgit rev-parse HEAD)")
grep -q '^CT ' <<<"$out"
check "cargo, fold: a row whose cargo main's change touches is not kept, with no comparison" $((!$?))
wgit reset -q --hard "$wcommit" || exit 1
# the check mode: the reads of a row's cargo are covered by a selection
# with a cargo, and not by one that lost them
python3 -I -c '
import json, sys
r = json.load(open(sys.argv[1]))
r["rows"] = {"CT": r["rows"]["CT"]}
json.dump(r, open(sys.argv[2], "w"))
r["rows"]["CT"] = {k: v for k, v in r["rows"]["CT"].items() if k != "cargo"}
json.dump(r, open(sys.argv[3], "w"))' "$tmp/ws-record.json" "$tmp/ws-check.json" "$tmp/ws-check-lost.json" || exit 1
(cd "$ws" && python3 -I "$top/tools/check_reads.py" check "$tmp/ws-check.json" > /dev/null)
check "cargo, check: a record with a cargo against itself: exit 0" $?
out=$(cd "$ws" && python3 -I "$top/tools/check_reads.py" check "$tmp/ws-check.json" "$tmp/ws-check-lost.json")
check "cargo, check: a selection that lost the row's cargo: exit 1" $(($? != 1))
has "cargo, check: it names a manifest the selection no longer reaches the row by" \
  "row CT reads tracked path a/Cargo.toml (cargo manifests), not covered" "$out"
has "cargo, check: and a file only build scripts read" "row CT reads tracked path a/cfg.rs (cargo build), not covered" "$out"

# check.sh with a record of this tree: a recorded row is reached by what it
# read, a recorded row that did not read the path is skipped, a row with no
# record runs; an added document reaches no recorded row that did not list
# docs/, an added test target no recorded row that does not read the
# package's manifest (cargo's discovery is not traced).
unset YAKOGL_CHECK_CONFIGS MESA_V3D_TREE
export CONNECTED_DEPS_DIR=$top/build/check/no-layout
reader="tools   tools/check_rows_selftest.sh"
other="tools   tools/check_selftests_selftest.sh"
# a test row of this tree, the first one a test file declares
IFS=$'\t' read -r _ tfeat ttarget tform _ < <(python3 -I tools/check_rows.py)
if [ "$tform" = every-declared ]; then testrow="test    $tfeat (tests/$ttarget.rs, every declared test)"; else testrow="test    $tfeat (tests/$ttarget.rs)"; fi
python3 -I -c '
import json, sys
json.dump({"commit": sys.argv[1], "rows": {
    sys.argv[2]: {"files": ["tools/check_rows.py", "docs/ci.md"], "dirs": [], "git": []},
    sys.argv[3]: {"files": ["tools/check_selftests.py"], "dirs": [], "git": []},
    sys.argv[4]: {"files": ["tests/%s.rs" % sys.argv[5]], "dirs": [], "git": []}}}, open(sys.argv[6], "w"))' \
  "$(git rev-parse HEAD)" "$reader" "$other" "$testrow" "$ttarget" "$tmp/here.json" || exit 1
cp tools/check.sh "$tmp/record-check.sh" || exit 1
gate_plan() {
  YAKOGL_CHECK_READS=$tmp/here.json YAKOGL_CHECK_READS_SCRIPT=$tmp/record-check.sh YAKOGL_CHECK_PLAN=1 \
    YAKOGL_CHECK_PATHS="$1" tools/check.sh --no-clippy --changed HEAD 2>&1 | sed 's/\x1b\[[0-9;]*m//g'
}
gate_plan docs/ci.md > "$tmp/known" &
gate_plan docs/a-new-document.md > "$tmp/new" &
gate_plan tests/check_reads_selftest_new_target.rs > "$tmp/newtest" &
# the record's script with other machinery (a set-up statement more): the
# record still answers, by the rows' definitions
sed 's/^QUICK=0$/QUICK=0; : other machinery/' tools/check.sh > "$tmp/drift-check.sh" || exit 1
grep -q '^QUICK=0; : other machinery$' "$tmp/drift-check.sh" || { echo "FAIL: no set-up line QUICK=0 in tools/check.sh"; exit 1; }
YAKOGL_CHECK_READS=$tmp/here.json YAKOGL_CHECK_READS_SCRIPT=$tmp/drift-check.sh YAKOGL_CHECK_PLAN=1 \
  YAKOGL_CHECK_PATHS=docs/ci.md tools/check.sh --no-clippy --changed HEAD 2>&1 | sed 's/\x1b\[[0-9;]*m//g' > "$tmp/drift" &
# issue #30781: the record's script with another report_row (main's
# e1b4b3593324), which no row runs; selftest_row's text names gap, and gap
# calls queue_line, flush_entries and report_row. Without the functions the
# rows ran, every self-test row's definition holds report_row; with them,
# a row that ran selftest_row and no_board_env still answers, and a row
# whose record has none (the test row) keeps the words' closure. The
# record's script with another selftest_row: the row that ran it does not
# answer.
parts_end='gate_file=tools/gate/modes.sh; eval "$GATE_PART"'
grep -qxF "$parts_end" tools/check.sh || { echo "FAIL: no line '$parts_end' in tools/check.sh"; exit 1; }
awk -v l="$parts_end" '{ print } $0 == l { print "report_row() { :; }" }' tools/check.sh > "$tmp/report-check.sh" &&
  awk -v l="$parts_end" '{ print } $0 == l { print "selftest_row() { :; }" }' tools/check.sh > "$tmp/selftest-check.sh" || exit 1
python3 -I -c '
import json, sys
r = json.load(open(sys.argv[1]))
for label in sys.argv[2:4]:
    r["rows"][label]["fns"] = ["no_board_env", "selftest_row"]
json.dump(r, open(sys.argv[4], "w"))' "$tmp/here.json" "$reader" "$other" "$tmp/here-fns.json" || exit 1
fn_plan() {
  YAKOGL_CHECK_READS=$1 YAKOGL_CHECK_READS_SCRIPT=$2 YAKOGL_CHECK_PLAN=1 \
    YAKOGL_CHECK_PATHS=docs/ci.md tools/check.sh --no-clippy --changed HEAD 2>&1 | sed 's/\x1b\[[0-9;]*m//g'
}
fn_plan "$tmp/here.json" "$tmp/report-check.sh" > "$tmp/report-words" &
fn_plan "$tmp/here-fns.json" "$tmp/report-check.sh" > "$tmp/report-fns" &
fn_plan "$tmp/here-fns.json" "$tmp/selftest-check.sh" > "$tmp/selftest-fns" &
# the listing with functions recorded for every row (a nightly's record):
# every row is still listed, each with the values its functions name
rowdefs() {
  env -u MAKEFLAGS -u CARGO_MAKEFLAGS YAKOGL_CHECK_ROWS_AT= YAKOGL_CHECK_ROW_DEFS=1 YAKOGL_CHECK_ROOT="$PWD" "$@" \
    bash tools/check.sh 2>/dev/null | grep $'^rowdef\t'
}
{ rowdefs > "$tmp/defs-words"
  cut -f2 "$tmp/defs-words" | sed 's/$/\tselftest_row no_board_env cargo_test cargo_build/' > "$tmp/fns-every"
  rowdefs YAKOGL_CHECK_ROW_FNS="$tmp/fns-every" > "$tmp/defs-fns"; } &
wait
out=$(cat "$tmp/known")
has "check.sh: the row that read the document is planned" "plan  $reader" "$out"
has "check.sh: the recorded row that did not read it is skipped" "skip  $other" "$out"
has "check.sh: the recorded test row that did not read it is skipped" "skip  $testrow" "$out"
grep -qE '^plan  tools   cts-selftest\.sh ' <<<"$out"
check "check.sh: a row with no record runs" $?
grep -qE '^check\.sh: reads record of [0-9a-f]{10}: 3 row\(s\) answer by what they read, 1 of them reached; 0 added path\(s\) cargo would find as a target' <<<"$out"
check "check.sh: it says how many rows the record answers for" $?
out=$(cat "$tmp/drift")
has "check.sh: machinery that differs from the record's: the row that read the document is planned" "plan  $reader" "$out"
has "check.sh: machinery that differs from the record's: a row that did not read it is skipped" "skip  $other" "$out"
out=$(cat "$tmp/report-words")
has "check.sh: another report_row in the record's script, no functions recorded: the row runs (#30781's case)" "plan  $other" "$out"
out=$(cat "$tmp/report-fns")
has "check.sh: another report_row in the record's script, which the row did not run: the record answers, the row is skipped" "skip  $other" "$out"
has "check.sh: the same, the row that read the document is planned" "plan  $reader" "$out"
has "check.sh: the same, a row whose record has no functions keeps its words' closure and runs" "plan  $testrow" "$out"
out=$(cat "$tmp/selftest-fns")
has "check.sh: another selftest_row in the record's script, which the row ran: the row runs" "plan  $other" "$out"
[ -s "$tmp/defs-words" ] && [ "$(cut -f2 "$tmp/defs-fns")" = "$(cut -f2 "$tmp/defs-words")" ]
listed=$?
check "check.sh: the rows' definitions by the functions they ran list every row ($(grep -c . "$tmp/defs-fns") of $(grep -c . "$tmp/defs-words"))" $listed
out=$(cat "$tmp/new")
has "check.sh: an added document reaches no recorded row that did not list its directory" "skip  $other" "$out"
has "check.sh: an added document does not reach a recorded test row" "skip  $testrow" "$out"
grep -qE '^plan  tools   cts-selftest\.sh ' <<<"$out"
check "check.sh: a row with no record runs for an added document too" $?
out=$(cat "$tmp/newtest")
has "check.sh: an added test target does not reach a recorded test row of another target" "skip  $testrow" "$out"
has "check.sh: an added test target does not reach a recorded tools row" "skip  $other" "$out"
grep -qE '^check\.sh: reads record of [0-9a-f]{10}: .* 1 added path\(s\) cargo would find as a target' <<<"$out"
check "check.sh: it counts the added path cargo would find" $?

# --carry (tools/gate/carry.sh): a run takes over from the one before it.
# The passes of an earlier run, each row at the commit it passed at; the
# change since that commit stands in (YAKOGL_CHECK_CARRY_PATHS). With the
# record above, the change of this run reaches the reader and the other row
# (both are planned without --carry); the change since the earlier run's
# commit is docs/ci.md, which the reader read and the other row did not. A
# cts-selftest.sh row has no record: by_message (before deqp_config in the
# script's order) passed earlier, deqp_config has no pass (it failed, was a
# gap or was not started). The earlier run's commit is this one, so no pass
# is older than the record.
head=$(git rev-parse HEAD)
early="tools   cts-selftest.sh check by_message"
late="tools   cts-selftest.sh check deqp_config"
carry_json() { # <file> <commit> <label>...: the passes of an earlier run
  python3 -I -c '
import json, sys
json.dump({"commit": sys.argv[2], "rows": {l: sys.argv[2] for l in sys.argv[3:]}}, open(sys.argv[1], "w"))' "$@"
}
carry_json "$tmp/carry.json" "$head" "$reader" "$other" "$early"
printf '%s docs/ci.md\n' "$head" > "$tmp/carry.paths"
echo 'not json' > "$tmp/carry-bad.json"
carry_plan() { # <passes file or -> <out>
  local c=()
  [ "$1" = - ] || c=(--carry "$1")
  YAKOGL_CHECK_READS=$tmp/here.json YAKOGL_CHECK_READS_SCRIPT=$tmp/record-check.sh YAKOGL_CHECK_PLAN=1 \
    YAKOGL_CHECK_CARRY_PATHS=$tmp/carry.paths YAKOGL_CHECK_PATHS="docs/ci.md tools/check_selftests.py" \
    tools/check.sh --no-clippy ${c[@]+"${c[@]}"} --changed HEAD 2>&1 | sed 's/\x1b\[[0-9;]*m//g' > "$2"
}
carry_plan "$tmp/carry.json" "$tmp/carry.out" &
carry_plan - "$tmp/carry.none" &
carry_plan "$tmp/carry-bad.json" "$tmp/carry.bad" &
carry_plan "$tmp/carry-missing.json" "$tmp/carry.missing" &
wait
line_of() { grep -nxF -- "$1" "$2" | head -1 | cut -d: -f1; }
out=$(cat "$tmp/carry.none")
has "carry, the control: without --carry the change reaches the other row" "plan  $other" "$out"
has "carry, the control: and the reader" "plan  $reader" "$out"
[ "$(line_of "plan  $early" "$tmp/carry.none")" -lt "$(line_of "plan  $late" "$tmp/carry.none")" ]
check "carry, the control: without --carry the rows run in the script's order" $?
out=$(cat "$tmp/carry.out")
has "carry: a row the earlier run passed and the change since does not reach is not run" \
  "skip  $other (passed at ${head:0:10}; the change since does not reach it)" "$out"
hasnt "carry: that row is not planned" "plan  $other" "$out"
has "carry: a row the change since the earlier run's commit reaches runs" "plan  $reader" "$out"
has "carry: it is put off where it stands" \
  "later $reader (passed at ${head:0:10}; the change since reaches it: it runs after the rows with no pass)" "$out"
has "carry: a row the record does not answer for runs again" "plan  $early" "$out"
has "carry: a row with no pass (failed, a gap, not started) runs" "plan  $late" "$out"
l_late=$(line_of "plan  $late" "$tmp/carry.out")
[ -n "$l_late" ] && [ "$(line_of "plan  $early" "$tmp/carry.out")" -gt "$l_late" ] &&
  [ "$(line_of "plan  $reader" "$tmp/carry.out")" -gt "$(grep -n '^plan  ' "$tmp/carry.out" | grep -vF -e "$early" -e "$reader" | tail -1 | cut -d: -f1)" ]
check "carry: the rows with no pass run first, the rows whose pass the change reaches after every other row" $?
grep -qE '^check\.sh: [0-9]+ ok, .*, 1 carried \(passed in an earlier run at a commit the change since does not reach\)' <<<"$out"
check "carry: the summary counts the carried row" $?
grep -qxF "check.sh: --carry: 3 row(s) passed at ${head:0:10}; the change since, 1 path(s), leaves 1 passed and reaches 2, which run after the rows with no pass" <<<"$out"
check "carry: it says how many passes of each commit hold" $?
for c in bad missing; do
  out=$(cat "$tmp/carry.$c")
  has "carry, an artifact $c: the other row runs" "plan  $other" "$out"
  has "carry, an artifact $c: the reader runs" "plan  $reader" "$out"
  hasnt "carry, an artifact $c: no row is put off" "later $reader (passed at ${head:0:10}; the change since reaches it: it runs after the rows with no pass)" "$out"
  [ "$(grep -c '^plan  ' "$tmp/carry.$c")" -eq "$(grep -c '^plan  ' "$tmp/carry.none")" ]
  check "carry, an artifact $c: every row the change reaches runs, as without --carry" $?
done
grep -q '^check\.sh: --carry .*: the passes of an earlier run are unreadable' "$tmp/carry.bad"
check "carry: it says the artifact is unreadable" $?
grep -q '^check\.sh: --carry .*: no passes of an earlier run' "$tmp/carry.missing"
check "carry: it says there is no artifact" $?

# --carry through real rows (the pool's demo rows, no reads record: a pass
# holds only where nothing changed since its commit): a first run with no
# artifact runs every row and writes the passes; a second one runs none of
# the rows that passed and nothing changed for, and runs the failed row
# again. Then an earlier run's passes at two commits: at the parent,
# nothing changed (carried, kept at the parent); at this commit docs/ci.md
# changed (the lane's reader runs after every other row, then passes, and
# is kept at this commit); the failed row has no pass and runs where it
# stands. With --until no row starts: the put-off row is left and loses its
# pass, the carried one keeps it, and a run whose every row is carried is
# clean.
parent=$(git rev-parse -q --verify HEAD~1)
check "carry demo: this checkout has the parent commit" $?
demo_dir=$(mktemp -d "$top/build/check/carry-demo.XXXXXX") || exit 1
mkdir -p "$demo_dir/target" || exit 1
carry_demo() { # <passes> <paths file> [<arguments>...]
  local f=$1 p=$2
  shift 2
  timeout 300 env -u YAKOGL_CHECK_JOBS -u MAKEFLAGS -u CARGO_MAKEFLAGS -u YAKOGL_CHECK_READS YAKOGL_CHECK_MEM_BUDGET_MB=999999 \
    CARGO_TARGET_DIR="$demo_dir/target" YAKOGL_CHECK_CARRY_PATHS="$p" \
    tools/check.sh --jobs 4 --carry "$f" "$@" --pool-demo "$demo_dir" 2>&1 | sed -u 's/\x1b\[[0-9;]*m//g'
  echo "rc=${PIPESTATUS[0]}"
}
passes_of() { python3 -I -c '
import json, sys
for l, c in sorted(json.load(open(sys.argv[1]))["rows"].items()): print(c + " " + l)' "$1" 2>&1; }
: > "$demo_dir/none.paths"
printf '%s docs/ci.md\n' "$head" > "$demo_dir/head.paths"
out=$(carry_demo "$demo_dir/chain.json" "$demo_dir/none.paths")
has "carry demo, first run: a row that passes runs" "ok    demo    passes [0s]" "$(sed -E 's/ \[[0-9]+s\]$/ [0s]/' <<<"$out")"
rec=$(passes_of "$demo_dir/chain.json")
has "carry demo, first run: its pass is written at this commit" "$head demo    passes" "$rec"
hasnt "carry demo, first run: a failed row has no pass" "$head demo    fails" "$rec"
hasnt "carry demo, first run: a gap has no pass" "$head demo    was not run" "$rec"
out=$(carry_demo "$demo_dir/chain.json" "$demo_dir/none.paths")
has "carry demo, second run: a row the first passed is not run" \
  "skip  demo    passes (passed at ${head:0:10}; the change since does not reach it)" "$out"
grep -qxE 'FAIL  demo    fails \[[0-9]+s\]' <<<"$out"
check "carry demo, second run: the row that failed runs again" $?
has "carry demo, second run: still red" "rc=1" "$out"
python3 -I -c '
import json, sys
json.dump({"commit": sys.argv[2], "rows": {"demo    passes": sys.argv[3], "demo    reads the lane'"'"'s file": sys.argv[2]}}, open(sys.argv[1], "w"))' \
  "$demo_dir/two.json" "$head" "$parent"
cp "$demo_dir/two.json" "$demo_dir/two-until.json" && cp "$demo_dir/two.json" "$demo_dir/one-until.json" || exit 1
out=$(carry_demo "$demo_dir/two.json" "$demo_dir/head.paths")
has "carry demo: a pass where nothing changed is carried" \
  "skip  demo    passes (passed at ${parent:0:10}; the change since does not reach it)" "$out"
has "carry demo: a pass the change reaches puts the row off" \
  "later demo    reads the lane's file (passed at ${head:0:10}; the change since reaches it: it runs after the rows with no pass)" "$out"
l_read=$(grep -nE "^ok    demo    reads the lane's file" <<<"$out" | cut -d: -f1)
[ -n "$l_read" ] && [ "$l_read" -gt "$(grep -nE '^ok    demo    row b' <<<"$out" | cut -d: -f1)" ] &&
  [ "$l_read" -gt "$(grep -nE '^FAIL  demo    fails' <<<"$out" | cut -d: -f1)" ]
check "carry demo: the put-off row runs after every other row, the failed one where it stands" $?
rec=$(passes_of "$demo_dir/two.json")
has "carry demo: the carried row is kept at the commit it passed at" "$parent demo    passes" "$rec"
has "carry demo: the put-off row that passed is kept at this commit" "$head demo    reads the lane's file" "$rec"
hasnt "carry demo: the failed row has no pass" "$head demo    fails" "$rec"
out=$(carry_demo "$demo_dir/two-until.json" "$demo_dir/head.paths" --until 1)
has "carry demo, --until: the put-off row is not started" \
  "left  demo    reads the lane's file (not started: --until passed; not run, not a pass)" "$out"
rec=$(passes_of "$demo_dir/two-until.json")
has "carry demo, --until: the carried row keeps its pass" "$parent demo    passes" "$rec"
hasnt "carry demo, --until: the row not started loses its pass" "$head demo    reads the lane's file" "$rec"
out=$(carry_demo "$demo_dir/one-until.json" "$demo_dir/head.paths" --until 1 --only 'demo    passes')
has "carry demo, --until, every row carried: exit 0" "rc=0" "$out"
has "carry demo, --until, every row carried: clean" "check.sh: clean" "$out"
rm -rf "$demo_dir"

# What a change of the gate's machinery reaches (rows_changed_by_script,
# row_defs_end in tools/gate/defs.sh): the set-up's flow (`setup`) reaches
# every row; its comments and layout reach none; the value of a constant it
# assigns reaches the rows that read it (`data:<name>` when the machinery
# reads it: every row). The merge base's script (YAKOGL_CHECK_BASE_SCRIPT)
# is this one with the text of its parts in their places (as
# gate_script_text reads it), edited; the change is the edit undone. Each
# case is modelled on a real diff:
#   comment  a trailing comment, a blank line and another indentation of
#            set-up statements: no row's definition changes and no
#            machinery; the rows whose program reads tools/check.sh (the
#            gate's self-tests) run, a recorded row that did not read the
#            change is skipped
#   data     a list in the set-up that one function of the rows names
#            (KNOB_V3D_SYMBOLS, the artefact rows' knob list) one letter
#            short: the rows that have the function run, not every row
#   feature  #23638's shape, one row's feature list, today in a check.rows
#            file (the merge base is a commit with tools/precompile/check.rows
#            edited, in an object directory of its own whose alternates are
#            the repository's objects, so nothing is written into them):
#            that row runs
#   flow     a statement of the set-up (another default of --jobs): every row
#   machdata a constant the machinery reads (ROW_DEF_VOLATILE, fn_tokens):
#            every row
notice="tools   tools/notice_selftest.py"
artrows=("no Mesa reference in the artefact" "no table in the artefact" "no test knob in the artefact")
IFS=$'\x1f' read -r -a pc_block < <(python3 -I tools/check_rows.py --blocks |
  awk -F'\x1f' '$1 == "row" && $2 == "tools/precompile/check.rows" && $3 ~ /^test / { print; exit }')
pcrow=${pc_block[2]-}
python3 -I -c '
import json, sys
r = json.load(open(sys.argv[1]))
r["rows"][sys.argv[2]] = {"files": ["tools/notice_selftest.py"], "dirs": [], "git": []}
r["rows"][sys.argv[3]] = {"files": ["tools/precompile/Cargo.toml"], "dirs": [], "git": []}
for label in sys.argv[5:]:
    r["rows"][label] = {"files": ["README.md"], "dirs": [], "git": []}
json.dump(r, open(sys.argv[4], "w"))' "$tmp/here.json" "$notice" "$pcrow" "$tmp/machinery.json" "${artrows[@]}" || exit 1
# machinery_case <case> <python expression of s, the script with its parts> [<env>...]
machinery_case() {
  local c=$1 expr=$2
  shift 2
  python3 -I -c '
import re, sys
s = re.sub(r"(?m)^gate_file=(tools/gate/[a-z_]+\.sh); eval \"\$GATE_PART\"\n", lambda m: open(m.group(1)).read(), open("tools/check.sh").read())
t = eval(sys.argv[1])
assert t != s or sys.argv[1] == "s", "the edit changed nothing"
open(sys.argv[2], "w").write(t)' "$expr" "$tmp/base-$c.sh" || { echo "FAIL: machinery case $c: the edit of the base does not apply"; fails=$((fails + 1)); return; }
  env "$@" YAKOGL_CHECK_BASE_SCRIPT="$tmp/base-$c.sh" YAKOGL_CHECK_READS="$tmp/machinery.json" YAKOGL_CHECK_READS_SCRIPT="$tmp/record-check.sh" \
    YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS="${MACHINERY_PATHS:-tools/check.sh}" tools/check.sh --no-clippy --changed HEAD 2>&1 |
    sed 's/\x1b\[[0-9;]*m//g' > "$tmp/machinery.$c" &
}
machinery_case comment 's.replace("NO_CLIPPY=0\n", "NO_CLIPPY=0  # until --no-clippy\n\n", 1).replace("\n  { echo \"check.sh: a line that loads a part", "\n      { echo \"check.sh: a line that loads a part", 1).replace("\nORDER_ONE=4\n", "\nORDER_ONE=4  # the runs in one thread\n", 1)'
machinery_case data 's.replace("KNOB_V3D_SYMBOLS=\"v3d_debug_set_draw_targets\"", "KNOB_V3D_SYMBOLS=\"v3d_debug_set_draw_target\"", 1)'
machinery_case flow 's.replace("JOBS=${YAKOGL_CHECK_JOBS:-1}\n", "JOBS=${YAKOGL_CHECK_JOBS:-2}\n", 1)'
machinery_case machdata 's.replace("ROW_DEF_VOLATILE=\" ROW_FNS_RAN ", "ROW_DEF_VOLATILE=\" ROW_FNS_RAN ROW_X ", 1)'
objs=$tmp/objects
mkdir -p "$objs" || exit 1
git_objs=(GIT_OBJECT_DIRECTORY="$objs" GIT_ALTERNATE_OBJECT_DIRECTORIES="$(git rev-parse --path-format=absolute --git-path objects)")
pc_file=tools/precompile/check.rows
pc_commit=
if [ -n "$pcrow" ] && pc_blob=$(python3 -I -c '
import sys
s = open(sys.argv[1]).read()
row = "\nrow: %s\nrun: " % sys.argv[2]
assert row in s, "no row %r" % sys.argv[2]
head, _, rest = s.partition(row)
run, nl, tail = rest.partition("\n")
assert "--features " in run, "no feature list in the run line"
sys.stdout.write(head + row + run + ",report-es2" + nl + tail)' "$pc_file" "$pcrow" | env "${git_objs[@]}" git hash-object -w --stdin) &&
  cp "$(git rev-parse --git-path index)" "$tmp/pc-index" &&
  pc_tree=$(env "${git_objs[@]}" GIT_INDEX_FILE="$tmp/pc-index" sh -c \
    'git read-tree HEAD && git add -u && git update-index --cacheinfo "100644,$1,$2" && git write-tree' - "$pc_blob" "$pc_file") &&
  pc_commit=$(env "${git_objs[@]}" GIT_AUTHOR_NAME=selftest GIT_AUTHOR_EMAIL=selftest@invalid GIT_COMMITTER_NAME=selftest \
    GIT_COMMITTER_EMAIL=selftest@invalid git commit-tree "$pc_tree" -m "machinery case feature"); then
  MACHINERY_PATHS=$pc_file machinery_case feature s "${git_objs[@]}" YAKOGL_CHECK_BASE_ROWS_AT="$pc_commit"
else
  echo "FAIL: machinery case feature: no base commit with $pc_file edited (row '${pcrow}')"
  fails=$((fails + 1))
fi
wait
every_line='^      every row: tools/check\.sh'
changed_rows() { sed -n 's/^      changed: //p' "$tmp/machinery.$1"; }
out=$(cat "$tmp/machinery.comment")
! grep -qE "$every_line" <<<"$out" && grep -q '^check\.sh: tools/check\.sh and the check\.rows files changed the definition of ' <<<"$out"
check "machinery, a comment and the layout of the set-up: no machinery, not every row" $?
[ -z "$(changed_rows comment)" ]
st=$?
check "machinery, a comment and the layout of the set-up: no row's definition changes ($(changed_rows comment | tr '\n' ';'))" $st
has "machinery, a comment of the set-up: a self-test that reads tools/check.sh runs" "plan  $reader" "$out"
has "machinery, a comment of the set-up: a recorded row that does not read it is skipped" "skip  $notice" "$out"
has "machinery, a comment of the set-up: a recorded test row is skipped" "skip  $testrow" "$out"
out=$(cat "$tmp/machinery.data")
! grep -qE "$every_line" <<<"$out"
st=$?
check "machinery, one function's list in the set-up: not every row ($(grep -E "$every_line" <<<"$out"))" $st
[ "$(changed_rows data | LC_ALL=C sort)" = "$(printf '%s\n' "${artrows[@]}" | LC_ALL=C sort)" ]
st=$?
check "machinery, one function's list in the set-up: the rows that have the function are the ones changed ($(changed_rows data | tr '\n' ';'))" $st
for l in "${artrows[@]}"; do
  has "machinery, one function's list in the set-up: $l runs" "plan  $l" "$out"
done
has "machinery, one function's list in the set-up: a recorded row that does not read it is skipped" "skip  $notice" "$out"
has "machinery, one function's list in the set-up: a recorded test row is skipped" "skip  $testrow" "$out"
if [ -n "$pc_commit" ]; then
  out=$(cat "$tmp/machinery.feature")
  ! grep -qE "$every_line" <<<"$out"
  st=$?
  check "machinery, one row's feature list in a check.rows file (#23638's shape): not every row ($(grep -E "$every_line" <<<"$out"))" $st
  [ "$(changed_rows feature)" = "$pcrow" ]
  st=$?
  check "machinery, one row's feature list: that row is the one changed ($(changed_rows feature | tr '\n' ';'))" $st
  has "machinery, one row's feature list: that row runs" "plan  $pcrow" "$out"
  has "machinery, one row's feature list: a recorded row that does not read it is skipped" "skip  $notice" "$out"
fi
out=$(cat "$tmp/machinery.flow")
has "machinery, a statement of the set-up: every row, by the set-up" "      every row: tools/check.sh (outside the row definitions: setup)" "$out"
has "machinery, a statement of the set-up: a recorded row that does not read it runs" "plan  $notice" "$out"
has "machinery, a statement of the set-up: a recorded test row runs" "plan  $testrow" "$out"
out=$(cat "$tmp/machinery.machdata")
has "machinery, a constant the machinery reads: every row, by that constant" "      every row: tools/check.sh (outside the row definitions: data:ROW_DEF_VOLATILE)" "$out"
has "machinery, a constant the machinery reads: a recorded row that does not read it runs" "plan  $notice" "$out"

# A recording run of a real test row (the small package yakogl-tools): a
# binary that passed before is run again, so the record names what it reads
# at run time (driver/tools/pvrlab/gl_test.c, which its tests open), and
# no file that only the test cache's key lists (git's listing of the tree).
if command -v cargo > /dev/null 2>&1; then
  cache=$(mktemp -d "$top/build/check/reads-cache.XXXXXX") || exit 1
  env -u YAKOGL_CHECK_READS YAKOGL_TEST_OK="$cache" YAKOGL_CHECK_NEXTEST=0 YAKOGL_CHECK_RECORD=deadbeef \
    tools/check.sh --cargo-test -p yakogl-tools > "$tmp/first" 2>&1
  # When this self-test is itself a row of a recording run (the gate on
  # main), a check.sh it starts inherits that run's preload and records
  # nothing itself (check.sh, READS_DIR). This one is the recording run
  # under test, so it starts without the outer run's preload and marks; the
  # run above ran the same binaries under them, so the outer record still
  # names what they read.
  own=(-u YAKOGL_CHECK_READS)
  if [ -n "${YAKOGL_CHECK_READS_PRELOADED-}" ]; then
    preload=
    for lib in ${LD_PRELOAD-}; do
      [ "$lib" = "$YAKOGL_CHECK_READS_PRELOADED/rowtrace.so" ] || preload="${preload:+$preload }$lib"
    done
    own+=(-u YAKOGL_CHECK_READS_PRELOADED -u YAKOGL_CHECK_READS_OWNER -u ROWTRACE_DIR -u ROWTRACE_ROOT)
    if [ -n "$preload" ]; then own+=("LD_PRELOAD=$preload"); else own+=(-u LD_PRELOAD); fi
  fi
  out=$(env "${own[@]}" YAKOGL_TEST_OK="$cache" YAKOGL_CHECK_NEXTEST=0 YAKOGL_CHECK_READS_RECORD="$tmp/rec" \
    tools/check.sh --cargo-test -p yakogl-tools 2>&1 | sed 's/\x1b\[[0-9;]*m//g')
  rm -rf "$cache"
  grep -qE 'test binaries: [1-9][0-9]* run, 0 skipped' <<<"$out"
  ran=$?
  check "recording: every test binary runs, none is skipped as passed before" $ran
  # what the recording run said, when it did not run the binaries
  [ $ran -eq 0 ] || { echo "  the recording run ended with:"; tail -n 20 <<<"$out" | sed 's/^/  | /'; }
  rec=$(python3 -I -c '
import json, sys
r = json.load(open(sys.argv[1]))["rows"]["test    -p yakogl-tools"]
print("\n".join("file " + f for f in r["files"]))
print("\n".join("names " + s for s in r["ls_names"] + r["ls_contents"] + r["git"]))' "$tmp/rec/record.json" 2>&1)
  has "recording: the record names a file a test binary reads at run time" "file driver/tools/pvrlab/gl_test.c" "$rec"
  hasnt "recording: the record does not name a file no binary reads" "file tools/mali/check.sh" "$rec"
  grep -q '^names ' <<<"$rec"
  check "recording: the test cache's key (ls-files -s of the tree) is not the row's read" $((!$?))
  fns=$(python3 -I -c '
import json, sys
print(" ".join(json.load(open(sys.argv[1]))["rows"]["test    -p yakogl-tools"].get("fns", ["none"])))' "$tmp/rec/record.json" 2>&1)
  [[ " $fns " == *" cargo_test "* ]]
  check "recording: the record names the functions of the gate the row ran (cargo_test): $fns" $?
  [[ " $fns " != *" report_row "* && " $fns " != *" run_row "* ]]
  check "recording: and not the gate's own (report_row, run_row)" $?
  # the check mode on a real record of this tree: every read the recording
  # gave the row reaches it by plan's rules
  out=$(python3 -I tools/check_reads.py check "$tmp/rec/record.json" 2>&1)
  rc=$?
  check "recording: check passes on the real record of this tree" $rc
  [ $rc -eq 0 ] || sed 's/^/  | /' <<<"$out" | tail -n 20
fi
cd "$top" || exit 2
checks_end || fails=$((fails + 1))
echo "check_reads_selftest: $fails failed"
[ "$fails" -eq 0 ]
