#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# cargo_test's cache: a recorded binary is skipped, a new key runs it again,
# a failing binary is named and never recorded. It writes its probe files
# into a tree of its own (below), so it runs beside other rows.
# gate-row: row: tools   check.sh test cache: record, skip, run again on a new key
# gate-row: run: tools/check_testcache_selftest.sh
#
# Pins tools/check.sh's test cache (cargo_test). A binary that passed in a
# run with YAKOGL_CHECK_RECORD is skipped by the next run with the same key;
# a new environment key or a changed run-time input runs it again; a
# failing binary turns the row red, is named, and is never recorded. A
# wrong skip hides a failure, so the cache is pinned here and run in the
# gate.
#
# And the input keys of the other rows (rowkey): a keyed row records, is
# not run again with the same key, runs again when an input changes, and a
# red keyed row is never recorded. Each key function is then checked on
# fixture rows: a change to an input it names moves the key, and any other
# change (a document, or the inputs of the other fixtures) leaves it. Of the
# live rows only this is asked: a row that declares a key gets one.
#
# All of it runs in $work/tree, a git worktree of HEAD with the checkout's
# uncommitted changes on top, so the keys hold what the checkout's hold (blob
# ids and paths from the top of the tree) and nothing in the checkout
# changes. The cache and the cargo target directory are $work's too: cargo
# names a workspace's units by their path in the workspace, so in a shared
# target directory this tree's builds would replace the checkout's.
set -u
cd -P "$(dirname "$0")/.." || exit 2
checkout=$PWD
fails=0
checks=0
mkdir -p build/check || exit 2
# drop_work <dir>: a run's directory, and its tree with git's note of it
# (--force twice: a tree whose making was cut is locked).
drop_work() {
  git worktree remove --force --force "$1/tree" 2>/dev/null
  rm -rf "$1"
}
# What a killed run left goes first (the pid in the name has ended).
for d in build/check/testcache-selftest.*; do
  p=${d#build/check/testcache-selftest.}
  p=${p%%.*}
  [ -d "$d" ] && [[ $p =~ ^[0-9]+$ ]] && ! kill -0 "$p" 2>/dev/null && drop_work "$d"
done
work=$(mktemp -d "$checkout/build/check/testcache-selftest.$$.XXXXXX") || exit 2
cleanup() {
  cd "$checkout" && drop_work "$work"
}
trap cleanup EXIT
trap 'exit 2' INT TERM
tree=$work/tree
cache=$work/cache
export CARGO_TARGET_DIR=$work/target
mkdir "$cache" || exit 2
# own_tree: makes $tree. A path that differs from HEAD, or is untracked and
# not ignored, is copied as it is in the checkout; a deleted one goes.
own_tree() {
  local p
  git -c checkout.workers=4 worktree add --detach --quiet "$tree" HEAD &&
    git --no-optional-locks diff --name-only --no-renames -z HEAD > "$work/changed" &&
    git ls-files -o --exclude-standard -z >> "$work/changed" || return 1
  while IFS= read -r -d '' p; do
    rm -rf "${tree:?}/$p" || return 1
    [ -f "$p" ] || [ -L "$p" ] || continue
    mkdir -p "$(dirname "$tree/$p")" && cp -a "$p" "$tree/$p" || return 1
  done < "$work/changed"
}
own_tree || { echo "check_testcache_selftest: cannot make its tree $tree"; exit 2; }
cd "$tree" || exit 2
[ -z "${MUTATE-}" ] || python3 "$HARNESS/mutate.py" "$MUTATE" || exit 2
expect() {
  local label=$1 pattern=$2 out=$3
  checks=$((checks + 1))
  grep -qE "$pattern" <<<"$out" || {
    echo "FAIL $label: no line matches '$pattern'"
    printf '%s\n' "$out" | sed 's/^/    /' | tail -15
    fails=$((fails + 1))
  }
}
same() {
  local label=$1 a=$2 b=$3 want=$4
  checks=$((checks + 1))
  if { [ "$want" = same ] && [ "$a" != "$b" ]; } || { [ "$want" = differ ] && [ "$a" = "$b" ]; }; then
    echo "FAIL $label: expected the keys to $want ($a / $b)"
    fails=$((fails + 1))
  fi
}
# The key functions of tools/gate/keys.sh, and the release archives' in
# artefact.sh, on fixture rows: each has its own inputs, and every probe
# below names all the fixtures whose key it moves, so a key that ignores a
# declared input fails, and so does one that holds an undeclared one. No
# live row is named here: a row added to the gate changes nothing below.
#
# The files under git are in $fix; $prog, beside the tree, has the programs
# and the tables. A function whose inputs are fixed paths (key_prove) has
# its probes in those paths of this tree.
fix=testcache_fixture
prog=../prog
mkdir -p $fix/{tree,python,cc,cc_python,perf} $prog || exit 2
for f in $fix/{tree,python,cc,cc_python,perf}/in.txt $fix/tree.txt $prog/{file,exe,tool,rlib,pco_shc,glslang,yakogl-tools,capture}; do
  echo "a fixture" > "$f"
done
chmod +x $prog/{exe,tool,pco_shc,glslang,yakogl-tools,capture}
echo "// made by yakogl-precompile commit=0123abc" > $prog/table.rs
mkdir -p build/precompiled
cp $prog/table.rs build/precompiled/check-powervr.rs
cp $prog/table.rs build/precompiled/check-gc7000.rs
# A program and the shared library it loads (key_program).
library() { echo "int fixture(void) { return $1; }" | cc -shared -fPIC -x c - -o $prog/libfixture.so; }
library 0 && echo 'int fixture(void); int main(void) { return fixture(); }' |
  cc -x c - -o $prog/linked -L$prog -lfixture "-Wl,-rpath,\$ORIGIN" ||
  { echo "check_testcache_selftest: cannot build the fixture program"; exit 2; }
# <fixture> <key function> <inputs>
cat > "$work/fixtures" <<EOF2
tree key_tree $fix/tree $fix/tree.txt
file key_file $prog/file
table key_table $prog/table.rs
exe key_exe tool $prog/exe
program key_program tool $prog/linked
toolchain key_toolchain
python key_python
python_row key_python_row $fix/python
cc_row key_host_cc_row $fix/cc
cc_python_row key_host_cc_python_row $fix/cc_python
perf_row key_perf_page_row $fix/perf
prove key_prove gpu-powervr
mesa key_mesa_table
spm key_spm_load
release key_release_archives
EOF2
# fixture_keys [VAR=value...]: "<fixture> <key>" for each, sorted, as
# check.sh makes a row's key (row_key, for the command `true`).
cat > "$work/fixture_keys.sh" <<'EOF2'
set -u
QUICK=0
for part in step keys artefact; do . "tools/gate/$part.sh" || exit 2; done
out=$(mktemp -d "$1/keys.XXXXXX") || exit 2
while read -r name spec; do
  {
    if text=$(row_key "$spec" true 2>&1); then
      echo "$name $(printf '%s\n' "$text" | sha256sum | cut -c1-64)"
    else
      echo "$name not made: $(printf '%s\n' "$text" | tail -1)"
    fi > "$out/$name"
  } &
done < "$1/fixtures"
wait
cat "$out"/* | sort
rm -r "$out"
EOF2
# The variables a key reads, as the caller may have them, are not the
# fixtures' (in every run alike).
no_env=(-u CC -u PYTHONPATH -u PCO_DEBUG -u RUSTFLAGS -u RUSTC_WRAPPER -u YAKOGL_CHECK_INNER_WRAPPER)
fixture_keys() {
  env -u YAKOGL_CHECK_INPUT_KEYS "${no_env[@]}" PCO_SHC=$prog/pco_shc PCO_SPM_LOAD_CAPTURE=$prog/capture \
    GLSLANG=$prog/glslang YAKOGL_TOOLS=$prog/yakogl-tools "$@" bash "$work/fixture_keys.sh" "$work"
}

git add $fix || exit 2
# key_prove asks prove.sh for the tool and the rlib it builds: here a stub
# that names the fixtures.
echo "echo $prog/tool $prog/rlib" > tools/precompile/prove.sh
k0=$(fixture_keys)
checks=$((checks + 1))
[ "$(grep -cE '^[a-z_]+ [0-9a-f]{64}$' <<<"$k0")" -eq "$(wc -l < "$work/fixtures")" ] ||
  { echo "FAIL fixture keys: not one key for each fixture:"; printf '%s\n' "$k0" | sed 's/^/    /'; fails=$((fails + 1)); }
# moves <label> "<fixture>..." [VAR=value...]: the keys that are not as in
# k0 are those of exactly these fixtures.
moves() {
  local label=$1 want got
  want=$(tr ' ' '\n' <<<"$2" | sort | xargs)
  shift 2
  got=$(comm -13 <(printf '%s\n' "$k0") <(fixture_keys "$@") | cut -d' ' -f1 | sort | xargs)
  checks=$((checks + 1))
  [ "$got" = "$want" ] ||
    { echo "FAIL $label: moved the keys of '$got', expected '$want'"; fails=$((fails + 1)); }
}
# added, edited, deleted <path> <label> "<fixture>...": the file so, then
# as it was.
added() {
  mkdir -p "$(dirname "$1")"
  echo probe > "$1"
  moves "$2" "$3"
  rm -f "$1"
}
edited() {
  cp -p "$1" "$work/restore"
  echo "# probe" >> "$1"
  moves "$2" "$3"
  cp -p "$work/restore" "$1"
}
deleted() {
  mv "$1" "$work/restore"
  moves "$2" "$3"
  mv "$work/restore" "$1"
}
probe=.testcache-selftest-probe
moves "nothing changed" ""
added docs/$probe "a document" ""
added $fix/$probe "a file beside the declared inputs" ""
# The files a row names: added to a directory, edited, deleted.
added $fix/tree/$probe "key_tree: a file added" "tree"
edited $fix/tree.txt "key_tree: a file edited" "tree"
deleted $fix/tree/in.txt "key_tree: a file deleted" "tree"
edited $fix/python/in.txt "key_python_row: its file" "python_row"
edited $fix/cc/in.txt "key_host_cc_row: its file" "cc_row"
edited $fix/cc_python/in.txt "key_host_cc_python_row: its file" "cc_python_row"
edited $fix/perf/in.txt "key_perf_page_row: its file" "perf_row"
# Files, tables and programs outside git, by content.
edited $prog/file "key_file: the file" "file"
deleted $prog/file "key_file: no file" "file"
edited $prog/table.rs "key_table: the table" "table"
sed -i 's/commit=0123abc/commit=4567def+dirty/' $prog/table.rs
moves "key_table: the commit in the table's mark" ""
edited $prog/exe "key_exe: the program" "exe"
edited $prog/linked "key_program: the program" "program"
library 1
moves "key_program: a library the program loads" "program"
library 0
# The paths the functions themselves name.
added tools/yakogl-tools/$probe "the yakogl-tools crate" "perf_row"
edited Cargo.toml "Cargo.toml" "perf_row release"
edited Cargo.lock "Cargo.lock" "perf_row release"
added tools/shaders/$probe "a shader source" "prove mesa release"
added tests/fixtures/precompile_testcache_probe.txt "a precompile fixture" "prove"
added tests/fixtures/precompile_counts/$probe "a pinned count" "prove"
edited tools/precompile/prove.sh "prove.sh" "prove release"
edited $prog/tool "key_prove: the tool" "prove"
edited $prog/rlib "key_prove: the rlib" "prove"
edited tools/glsl2usc.sh "glsl2usc.sh" "mesa"
edited tests/reference/blobs.rs "the committed Mesa table" "mesa release"
edited $prog/yakogl-tools "key_mesa_table: yakogl-tools" "mesa"
edited $prog/pco_shc "key_mesa_table: pco_shc" "mesa"
edited $prog/glslang "key_mesa_table: glslang" "mesa"
edited tools/pco_shc/gen_spm_load.py "the load shader's generator" "spm"
added tools/pco_shc/spm_load/$probe "the committed load shader" "spm"
edited $prog/capture "key_spm_load: capture_spm_load" "spm"
added src/$probe "a library source" "release"
added third_party/mesa-26.2.1/$probe "a C source build.rs compiles" "release"
edited build/precompiled/check-powervr.rs "the PowerVR table" "release"
edited build/precompiled/check-gc7000.rs "the GC7000 table" "release"
# The environment: the toolchain's variables, files and programs, the
# interpreter's, the Mesa table's.
toolchain="toolchain perf_row prove release"
moves "RUSTFLAGS" "$toolchain" RUSTFLAGS=--cfg=testcache_probe
moves "RUSTC_WRAPPER" "$toolchain" RUSTC_WRAPPER=testcache-probe
moves "the compiler slots' wrapper" "" RUSTC_WRAPPER="$PWD/tools/check_rustc_slot.py"
added .cargo/config "a cargo configuration file" "$toolchain"
moves "PYTHONPATH" "python python_row cc_python_row" PYTHONPATH=/nonexistent
moves "PCO_DEBUG" "mesa" PCO_DEBUG=probe
moves "a variable no key names" "" TESTCACHE_PROBE=1
# another_version <program> "<fixture>...": a program of that name, first in
# PATH, that gives another version.
another_version() {
  mkdir -p "$work/version/$1"
  printf '#!/bin/sh\necho "testcache probe"\n' > "$work/version/$1/$1"
  chmod +x "$work/version/$1/$1"
  moves "another $1" "$2" PATH="$work/version/$1:$PATH"
}
another_version rustc "$toolchain"
another_version cargo "$toolchain"
another_version clang "$toolchain"
another_version nm "$toolchain"
another_version cc "$toolchain cc_row cc_python_row"
another_version python3 "python python_row cc_python_row"
another_version rustup "release"
# A program that is not there is a key not made, never a key without it.
unmade() {
  local f=$1
  shift
  expect "$f: a program that is not there" "^$f not made: " "$(fixture_keys "$@")"
}
unmade mesa PCO_SHC=/nonexistent
unmade spm PCO_SHC=/nonexistent
mv $prog/exe "$work/restore"
unmade exe
mv "$work/restore" $prog/exe
echo "check_testcache_selftest: $checks checks run (planned $checks), $fails failed"
[ "$fails" -eq 0 ]
