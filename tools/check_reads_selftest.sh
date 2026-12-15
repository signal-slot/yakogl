#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: **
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
for f in docs/a.md docs/b.md tools/a.sh tools/b.sh tools/c.py data/one.txt data/two.txt Cargo.toml tests/t.rs; do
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
# rows R-Z: what git cat-file, diff and status read. `<rev>:<path>` is from
# the root of the tree wherever git runs; only ./ and ../ are relative
printf 'P 1.1\ng %s\x1fcat-file\x1f-e\x1fHEAD:docs/a.md\ng %s/tools\x1f-C\x1f..\x1fcat-file\x1f-p\x1fHEAD:docs/b.md\n' "$root" "$root" > "$tr/160.5"
printf 'P 1.1\ng %s/tools\x1fcat-file\x1f-e\x1fHEAD:docs/a.md\ng %s/tools\x1fshow\x1fHEAD:./a.sh\n' "$root" "$root" > "$tr/161.5"
printf 'P 1.1\ng %s\x1fcat-file\x1f--batch\n' "$root" > "$tr/162.5"
printf 'P 1.1\ng %s\x1fdiff\x1f--quiet\x1fHEAD\x1f--\x1fdocs\x1f:!docs/b.md\n' "$root" > "$tr/163.5"
printf 'P 1.1\ng %s\x1fdiff\x1f--quiet\n' "$root" > "$tr/164.5"
printf 'P 1.1\ng %s\x1fstatus\x1f--short\x1fdata\n' "$root" > "$tr/165.5"
printf 'P 1.1\ng %s\x1fstatus\x1f--short\n' "$root" > "$tr/166.5"
printf 'P 1.1\ng %s\x1fls-files\x1f:!docs\x1ftools\n' "$root" > "$tr/167.5"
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
  printf 'R\tok\t160.5\t-\tcat_file\n'
  printf 'S\tok\t161.5\t-\tcat_file_sub\n'
  printf 'T\tok\t162.5\t-\tcat_file_batch\n'
  printf 'U\tok\t163.5\t-\tdiff_spec\n'
  printf 'V\tok\t164.5\t-\tdiff_all\n'
  printf 'W\tok\t165.5\t-\tstatus_spec\n'
  printf 'X\tok\t166.5\t-\tstatus_all\n'
  printf 'Y\tok\t167.5\t-\tls_excl\n'
} > "$tmp/rows.tsv"
(cd "$tree" && python3 -I "$top/tools/check_reads.py" reduce "$tr" "$tmp/rows.tsv" "$commit" "$tmp/record.json")
check "reduce: the record is made" $?
rec=$(python3 -I -c '
import json, sys
r = json.load(open(sys.argv[1]))
print("commit " + r["commit"])
for label, v in sorted(r["rows"].items()):
    for k in sorted(v):
        print(label + " " + k + " " + " ".join(x or "." for x in v[k]))' "$tmp/record.json")
has "reduce: the record names its commit" "commit $commit" "$rec"
has "reduce: a row's files, its children's and grandchildren's included" "A files data/one.txt docs/a.md tools/a.sh" "$rec"
has "reduce: a directory a row listed" "A dirs data" "$rec"
hasnt "reduce: a row whose own program is not among its reads has no record (the trace missed what it ran)" "B files docs/b.md" "$rec"
hasnt "reduce: a row that failed has no record (its reads stop where it failed)" "C files tools/a.sh" "$rec"
has "reduce: git show <rev>:<path> reads the path, git rev-parse no file, git's own looks are not reads" "D files docs/b.md" "$rec"
has "reduce: git grep reads every file" "E git contents" "$rec"
has "reduce: git ls-files of the whole tree reads every name" "F git names" "$rec"
has "reduce: cargo's own looks are not reads; its units' dep-info and the build scripts' inputs are" \
  "F files docs/a.md docs/b.md tools/c.py" "$rec"
has "reduce: a directory a build script's rerun-if-changed names is listed" "F dirs docs" "$rec"
hasnt "reduce: a row that ran cargo with no dep-info has no record" "I files " "$rec"
has "reduce: a unit cargo found fresh is known by its fingerprint" "J files docs/b.md" "$rec"
has "reduce: git in another repository reads nothing of the tree" "G git " "$rec"
hasnt "reduce: a row the trace never saw has no record" "H files " "$rec"
# issue #25328: a test row read every file under TEST_TREE_PATHS, so one
# change there reached every test row. Now a binary's own reads are its row's.
has "reduce: a test binary's reads at run time are its row's, and nothing else of the test tree" \
  "K files data/one.txt tests/t.rs" "$rec"
has "reduce: a path a test binary or cargo looked for and did not find is a probe" "K probes .cargo/config.toml data/opt.txt" "$rec"
has "reduce: cargo's listing of tests/ is not in the record (discovery: plan answers it by scopes)" "K dirs " "$rec"
has "reduce: the pathspecs of ls-files that prints names, from the top and from a directory" "L ls_names data tools/c.py" "$rec"
has "reduce: ls-files -s prints what the contents are" "L ls_contents docs" "$rec"
has "reduce: ls-files with pathspecs reads no whole tree" "L git " "$rec"
has "reduce: the top of the tree listed (\"\", printed .)" "M dirs ." "$rec"
has "reduce: a probe that .gitignore ignores is not kept" "M probes tools/new.sh" "$rec"
has "reduce: ls-files with a magic pathspec reads every name" "N git names" "$rec"
has "reduce: git grep -- <pathspec> reads the contents under its pathspec" "O ls_contents *.rs" "$rec"
has "reduce: git grep -- <pathspec> reads no whole tree" "O git " "$rec"
has "reduce: git grep at a revision reads every file (not narrowed)" "Q git contents" "$rec"
has "reduce: cat-file <rev>:<path> reads the path from the root of the tree, also with -C <dir>" "R files docs/a.md docs/b.md" "$rec"
has "reduce: <rev>:<path> from a subdirectory is still from the root; ./ is from the subdirectory" "S files docs/a.md tools/a.sh" "$rec"
has "reduce: cat-file --batch reads every file" "T git contents" "$rec"
has "reduce: diff -- <pathspec> reads those contents (an exclusion drops out)" "U ls_contents docs" "$rec"
has "reduce: diff without -- reads every file" "V git contents" "$rec"
has "reduce: status with a pathspec reads those contents" "W ls_contents data" "$rec"
has "reduce: status without one reads every file" "X git contents" "$rec"
has "reduce: an exclusion beside a pathspec leaves the pathspec" "Y ls_names tools" "$rec"

# check-row <row> <globs> <its trace files...>: tools/check_reads.py
# check-row on one row of the trace above with those `reads:` globs, the
# row's own processes in a directory of their own (as run_row gives each
# row); its output, then its exit status
check_row() {
  local row=$1 globs=$2 f
  shift 2
  rm -rf "$tmp/rowtrace" && mkdir "$tmp/rowtrace" || exit 1
  for f in "$@"; do cp "$tr/$f" "$tmp/rowtrace/" || exit 1; done
  grep "^$row	" "$tmp/rows.tsv" > "$tmp/cr-row"
  tr ' ' '\n' <<<"$globs" > "$tmp/cr-globs"
  (cd "$tree" && python3 -I "$top/tools/check_reads.py" check-row "$tmp/rowtrace" "$tmp/cr-row" "$tmp/cr-globs")
  echo "status $?"
}
out=$(check_row A 'tools/a.sh docs/*.md data/*' 10.5 11.6 12.7)
has "check-row: a row that read only what its globs match passes" "status 0" "$out"
out=$(check_row A 'tools/a.sh docs/*' 10.5 11.6 12.7)
has "check-row: a read no glob matches fails the row" "status 1" "$out"
has "check-row: the file it read is named" "reads data/one.txt, which its reads: lines do not declare (read)" "$out"
out=$(check_row A 'tools/a.sh docs/** data' 10.5 11.6 12.7)
has "check-row: a directory's name is not a glob of its files (git's :(glob))" \
  "reads data/one.txt, which its reads: lines do not declare (read)" "$out"
out=$(check_row A 'tools/*.sh **/*.md data/**' 10.5 11.6 12.7)
has "check-row: * stops at /, ** crosses it" "status 0" "$out"
out=$(check_row B 'tools/b.sh' 20.5)
has "check-row: a row the trace did not see run is not judged, and why" \
  "its reads are not checked: the trace did not see the row's own program read" "$out"
has "check-row: a row not judged exits 3" "status 3" "$out"
out=$(check_row E 'docs/** tools/**' 50.5)
has "check-row: git grep of the whole tree is a read of every file" \
  "reads **, which its reads: lines do not declare (git read every file of the tree)" "$out"
out=$(check_row E '**' 50.5)
has "check-row: ** is the whole tree" "status 0" "$out"
out=$(check_row L 'data/** tools/c.py docs/**' 110.5)
has "check-row: ls-files of a directory is declared by a glob of its entries" "status 0" "$out"
out=$(check_row L 'data/one.txt data/two.txt tools/c.py docs/**' 110.5)
has "check-row: ls-files of a directory reads a new entry of it too" "status 1" "$out"
out=$(check_row O '**/*.rs' 140.5)
has "check-row: git grep -- <pathspec> is declared by that glob" "status 0" "$out"
out=$(check_row O 'src/*.rs' 140.5)
has "check-row: git grep -- <pathspec> wider than the globs fails" "status 1" "$out"
# a walker: a row that lists a directory and reads in two of its
# subdirectories reads what a new subdirectory holds, not only today's
walk=$tmp/walk
mkdir -p "$walk/w/a" "$walk/w/b" "$walk/t" "$tmp/wtrace" || exit 1
echo 1 > "$walk/w/a/1.txt" && echo 2 > "$walk/w/b/2.txt" && echo r > "$walk/t/r.sh"
git -C "$walk" init -q && git -C "$walk" add . || exit 1
wroot=$(cd "$walk" && pwd -P)
printf 'P 1.1\no %s/t/r.sh\nd %s/w\no %s/w/a/1.txt\no %s/w/b/2.txt\n' "$wroot" "$wroot" "$wroot" "$wroot" > "$tmp/wtrace/10.5"
printf 'W\tok\t10.5\t-\tbash\tt/r.sh\n' > "$tmp/wrow"
walk_row() {
  tr ' ' '\n' <<<"$1" > "$tmp/cr-globs"
  (cd "$walk" && python3 -I "$top/tools/check_reads.py" check-row "$tmp/wtrace" "$tmp/wrow" "$tmp/cr-globs")
  echo "status $?"
}
out=$(walk_row 't/r.sh w/a/1.txt w/b/2.txt')
has "check-row: a walker that declares only today's entries fails" "status 1" "$out"
has "check-row: it names the walked directory" \
  "reads w/a/1.txt, which its reads: lines do not declare (read in walking w: a new entry of w is not declared)" "$out"
out=$(walk_row 't/r.sh w/*/*.txt')
has "check-row: a walker that declares a glob of every entry passes" "status 0" "$out"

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
hasnt "plan: a row whose definition changed since the record answers by its scopes, not its record" "valid A" "$out"
out=$(plan "ALL" HEAD docs/a.md)
hasnt "plan: when the machinery changed, no record answers" "valid D" "$out"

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
hasnt "plan: an added target reaches no test row by the record (by scopes, in check.sh)" "want K" "$out"
out=$(plan "" HEAD build/gen.rs)
has "plan: an added path .gitignore ignores is wide (its probes are not kept)" "wide build/gen.rs" "$out"
git -C "$tree" rm -q data/two.txt || exit 1
out=$(plan "" HEAD data/two.txt)
has "plan: a path removed under a directory a row listed reaches it" "want A" "$out"
hasnt "plan: a path known at the record's commit is not wide" "wide data/two.txt" "$out"
hasnt "plan: a removed path that leaves its directory does not change the top's listing" "want M" "$out"
git -C "$tree" rm -q data/one.txt || exit 1
out=$(plan "" HEAD data/one.txt data/two.txt)
has "plan: removing the last files of a directory changes the listing above it" "want M" "$out"
git -C "$tree" reset -q --hard || exit 1

# The change from the record's commit to the base: a row it reaches may
# read other files now, and reaches by its scopes.
echo edited >> "$tree/tools/c.py"
git -C "$tree" -c user.name=t -c user.email=t@t commit -qam edit || exit 1
out=$(plan "" HEAD docs/a.md)
has "plan: the change since the record is counted (rows E, Q, T, V and X read every file, F its dep-info names it)" "drift 1 6" "$out"
hasnt "plan: a row that read a file changed since the record does not answer by it" "valid F" "$out"
has "plan: a row the change since the record does not reach still answers" "valid A" "$out"
has "plan: and is reached by what it read" "want A" "$out"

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
printf 'S\tfail\t%s\t-\tbash\n' "$shell" > "$tmp/row.fail"
(cd "$tree" && python3 -I "$top/tools/check_reads.py" reduce-row "$tmp/row" "$tmp/row.fail" "$tmp/rows.d.S.json")
mkdir "$tmp/rows.d" && mv "$tmp/rows.d.R.json" "$tmp/rows.d/R.json" && mv "$tmp/rows.d.S.json" "$tmp/rows.d/S.json" || exit 1
printf '{"T": {"files": ["docs/a.md"], "dirs": [], "probes": [], "git": [], "ls_names": [], "ls_contents": []}}' > "$tmp/rows.d/T.json"
(cd "$tree" && python3 -I "$top/tools/check_reads.py" merge "$tmp/rows.d" "$commit" "$tmp/merged.json" > /dev/null)
check "merge: the record is made from the rows' records" $?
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

# check.sh with a record of this tree: a recorded row is reached by what it
# read, a recorded row that did not read the path is skipped, a row with no
# record reaches by its scopes; an added document reaches no recorded row
# that did not list docs/, an added test target reaches the recorded test
# rows by its scopes and targets (cargo's discovery is not traced).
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
wait
out=$(cat "$tmp/known")
has "check.sh: the row that read the document is planned" "plan  $reader" "$out"
has "check.sh: the recorded row that did not read it is skipped" "skip  $other" "$out"
has "check.sh: the recorded test row that did not read it is skipped" "skip  $testrow" "$out"
grep -qE '^plan  tools   cts-selftest\.sh ' <<<"$out"
check "check.sh: a row with no record reaches by its scopes (a document still reaches the tools rows)" $?
grep -qE '^check\.sh: reads record of [0-9a-f]{10}: 3 row\(s\) answer by what they read, 1 of them reached; 0 added path\(s\) it cannot answer for' <<<"$out"
check "check.sh: it says how many rows the record answers for" $?
out=$(cat "$tmp/new")
has "check.sh: an added document reaches no recorded row that did not list its directory" "skip  $other" "$out"
has "check.sh: an added document does not reach a recorded test row" "skip  $testrow" "$out"
grep -qE '^plan  tools   cts-selftest\.sh ' <<<"$out"
check "check.sh: an added document reaches a row with no record by its scopes" $?
out=$(cat "$tmp/newtest")
has "check.sh: an added test target reaches the recorded test rows by its scopes and targets" "plan  $testrow" "$out"
has "check.sh: an added test target does not reach a recorded tools row" "skip  $other" "$out"
grep -qE '^check\.sh: reads record of [0-9a-f]{10}: .* 1 added path\(s\) it cannot answer for, by their scopes: .*tests' <<<"$out"
check "check.sh: it names the added path it cannot answer for, and its scopes" $?

# A recording run of a real test row (the small package yakogl-tools): a
# binary that passed before is run again, so the record names what it reads
# at run time (driver/tools/pvrlab/gl_test.c, which its tests open), and
# none of TEST_TREE_PATHS that it does not read.
if command -v cargo > /dev/null 2>&1; then
  cache=$(mktemp -d "$top/build/check/reads-cache.XXXXXX") || exit 1
  env -u YAKOGL_CHECK_READS YAKOGL_TEST_OK="$cache" YAKOGL_CHECK_NEXTEST=0 YAKOGL_CHECK_RECORD=deadbeef \
    tools/check.sh --cargo-test -p yakogl-tools > "$tmp/first" 2>&1
  # When this self-test is itself a row of a gate run, a check.sh it starts
  # inherits that run's preload and traces nothing itself (check.sh,
  # TRACE_DIR). This one is the recording run under test, so it starts
  # without the outer run's preload and marks; the run above ran the same
  # binaries under them, so the outer trace still names what they read.
  own=(-u YAKOGL_CHECK_READS)
  if [ -n "${YAKOGL_CHECK_TRACE_PRELOADED-}" ]; then
    preload=
    for lib in ${LD_PRELOAD-}; do
      [ "$lib" = "$YAKOGL_CHECK_TRACE_SO" ] || preload="${preload:+$preload }$lib"
    done
    own+=(-u YAKOGL_CHECK_TRACE_PRELOADED -u YAKOGL_CHECK_TRACE_OWNER -u YAKOGL_CHECK_TRACE_SO -u ROWTRACE_DIR -u ROWTRACE_ROOT)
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
  hasnt "recording: the record does not name a file of TEST_TREE_PATHS no binary reads" "file tools/mali/check.sh" "$rec"
  grep -q '^names ' <<<"$rec"
  check "recording: the test cache's keys (ls-files -s of TEST_TREE_PATHS) are not the row's reads" $((!$?))
fi
cd "$top" || exit 2
checks_end || fails=$((fails + 1))
echo "check_reads_selftest: $fails failed"
[ "$fails" -eq 0 ]
