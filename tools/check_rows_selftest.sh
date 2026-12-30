#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/check_rows.py, the collector of the gate rows a test
# file declares in its header (`//! gate: test <features>`), and of the rows
# tools/check.sh makes of them. A stand-in tree for the collector's rules;
# then this tree: every declared row is in the full plan with its label, and
# a change of a declaring file plans its rows. No row names this file: the
# gate runs it as one of the self-tests tools/check_selftests.py lists.
set -u
cd "$(dirname "$0")/.." || exit 2
top=$PWD
tool=$top/tools/check_rows.py
tmp=$(mktemp -d "${TMPDIR:-/tmp}/check_rows.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT
fails=0
ok() { echo "ok: $1"; }
bad() {
  echo "FAIL: $1"
  fails=$((fails + 1))
}

# A stand-in tree: two GPUs and the features a row may name.
tree=$tmp/tree
mkdir -p "$tree/tests/common" "$tree/src" || exit 1
cat > "$tree/Cargo.toml" <<'EOF'
[package]
name = "standin"

[features]
default = []
host-test = []
gpu-powervr = []
gpu-vivante = []
vivante-other = ["gpu-vivante"]
report-es2 = [
  "host-test",
]

[dev-dependencies]
gpu-other = "1"
EOF
cat > "$tree/tests/b_two.rs" <<'EOF'
//! Two rows, in the order of the file.
//!
//! gate: test host-test,gpu-vivante,report-es2
//!   gate:   test   host-test,gpu-powervr   also local
//! gate: test host-test,vivante-other every-declared
//! gate: test host-test,gpu-vivante every-declared also local
#![cfg(feature = "host-test")]
EOF
cat > "$tree/tests/a_one.rs" <<'EOF'
//! gate: test host-test,gpu-powervr,report-es2
// gate: test host-test,gpu-vivante (a plain comment declares nothing)
EOF
echo '// no gate line' > "$tree/tests/common/mod.rs"
echo '//! gate: test host-test,gpu-powervr' > "$tree/tests/untracked.rs"
# a target of several modules: its main.rs declares, its modules do not
mkdir -p "$tree/tests/c_dir" || exit 1
printf '//! gate: test host-test,gpu-vivante\nmod part;\n' > "$tree/tests/c_dir/main.rs"
echo '// a module of c_dir' > "$tree/tests/c_dir/part.rs"
git -C "$tree" init -q && git -C "$tree" add Cargo.toml tests/b_two.rs tests/a_one.rs tests/common/mod.rs \
  tests/c_dir/main.rs tests/c_dir/part.rs || exit 1

want="test	host-test,gpu-powervr,report-es2	a_one	plain	
test	host-test,gpu-vivante,report-es2	b_two	plain	
test	host-test,gpu-powervr	b_two	plain	local
test	host-test,vivante-other	b_two	every-declared	
test	host-test,gpu-vivante	b_two	every-declared	local
test	host-test,gpu-vivante	c_dir	plain	"
got=$(cd "$tree" && python3 -I "$tool" 2> "$tmp/err")
rc=$?
if [ "$rc" -eq 0 ] && [ "$got" = "$want" ]; then
  ok "the rows of the stand-in tree, by path and then in the file's order; a tests/<t>/main.rs declares its target's rows; untracked and plain comments declare none; the form is never empty, also local comes last; a feature that turns on one gpu-* feature is the set's GPU"
else
  bad "the rows of the stand-in tree: rc $rc"
  diff <(echo "$want") <(echo "$got")
  cat "$tmp/err"
fi

# --test-blocks: the same rows as --blocks prints a declared row: the label,
# local from also, the target in `tests:` and check.sh's function
# for an every-declared row, cargo_test with --test for a plain one
us=$'\x1f'
tb() { printf 'row%stests/%s%s%s%s%s%s%s%s%s%s%s%s%s%s%s%s' "$us" "$1" "$us" "$2" "$us" "$3" "$us" "$us" "$us" "$us" "$us" "$us" "$us" "$us" "$4" "$us" "$us"; }
tbc() { printf 'cargo_test%s--no-fail-fast%s--no-default-features%s--features%s%s%s--test%s%s' "$us" "$us" "$us" "$us" "$1" "$us" "$us" "$2"; }
want="$(tb a_one.rs 'test    host-test,gpu-powervr,report-es2 (tests/a_one.rs)' '' '')$(tbc host-test,gpu-powervr,report-es2 a_one)
$(tb b_two.rs 'test    host-test,gpu-vivante,report-es2 (tests/b_two.rs)' '' '')$(tbc host-test,gpu-vivante,report-es2 b_two)
$(tb b_two.rs 'test    host-test,gpu-powervr (tests/b_two.rs)' local '')$(tbc host-test,gpu-powervr b_two)
$(tb b_two.rs 'test    host-test,vivante-other (tests/b_two.rs, every declared test)' '' b_two)every_declared_test${us}b_two${us}host-test,vivante-other
$(tb b_two.rs 'test    host-test,gpu-vivante (tests/b_two.rs, every declared test)' local b_two)every_declared_test${us}b_two${us}host-test,gpu-vivante
$(tb c_dir/main.rs 'test    host-test,gpu-vivante (tests/c_dir/main.rs)' '' '')$(tbc host-test,gpu-vivante c_dir)"
got=$(cd "$tree" && python3 -I "$tool" --test-blocks 2> "$tmp/err")
if [ "$got" = "$want" ]; then
  ok "--test-blocks: the test files' rows as declared rows; a target of several modules is labelled with its main.rs"
else
  bad "--test-blocks"
  diff <(tr "$us" '|' <<<"$want") <(tr "$us" '|' <<<"$got")
  cat "$tmp/err"
fi

if (cd "$tree" && python3 -I "$tool" extra > "$tmp/out" 2> "$tmp/err"); then
  bad "an argument is accepted"
elif grep -q '^usage: ' "$tmp/err" && [ ! -s "$tmp/out" ]; then
  ok "an argument is refused with the usage"
else
  bad "an argument is refused without the usage"
fi

# --help and -h alone: the usage on stdout, nothing on stderr, exit 0, before
# YAKOGL_CHECK_ROWS_AT is checked and before git is asked anything (the empty
# PATH holds no git). With another argument they are refused like any other.
python=$(command -v python3) || exit 1
for help in --help -h; do
  if (cd "$tmp" && PATH= YAKOGL_CHECK_ROWS_AT=no-such-rev "$python" -I "$tool" "$help" > "$tmp/out" 2> "$tmp/err") &&
    grep -q '^usage: ' "$tmp/out" && [ ! -s "$tmp/err" ]; then
    ok "$help prints the usage on stdout and exits 0"
  else
    bad "$help does not print the usage on stdout with exit 0"
    cat "$tmp/err"
  fi
  for args in "$help extra" "$help --blocks" "--blocks $help" "--test-blocks $help" "$help $help"; do
    # shellcheck disable=SC2086 # the words of $args are the arguments
    (cd "$tree" && python3 -I "$tool" $args > "$tmp/out" 2> "$tmp/err")
    rc=$?
    if [ "$rc" -eq 1 ] && grep -q '^usage: ' "$tmp/err" && [ ! -s "$tmp/out" ]; then
      ok "'$args' is refused with the usage"
    else
      bad "'$args' is not refused with the usage: rc $rc"
    fi
  done
done

# refused <what> <file> <line> <reason>: the stand-in tree with <line> added
# to <file> is refused, nothing is printed on stdout, and stderr says <reason>.
refused() {
  local what=$1 file=$2 line=$3 reason=$4 t=$tmp/refused
  rm -rf "$t" && cp -a "$tree" "$t" || exit 1
  mkdir -p "$t/$(dirname "$file")"
  printf '%s\n' "$line" >> "$t/$file"
  git -C "$t" add "$file" || exit 1
  if (cd "$t" && python3 -I "$tool" > "$tmp/out" 2> "$tmp/err"); then
    bad "$what: accepted"
  elif [ -s "$tmp/out" ]; then
    bad "$what: refused, but rows were printed"
  elif grep -qF -- "$reason" "$tmp/err"; then
    ok "$what: refused"
  else
    bad "$what: refused without saying '$reason'"
    cat "$tmp/err"
  fi
}
refused "a gate line in a module of tests/" tests/common/mod.rs '//! gate: test host-test,gpu-powervr' \
  'tests/common/mod.rs:2: a gate line outside a root tests/<name>.rs or tests/<name>/main.rs declares no row'
refused "a gate line under src/" src/lib.rs '//! gate: test host-test,gpu-powervr' \
  'src/lib.rs:1: a gate line outside a root tests/<name>.rs or tests/<name>/main.rs declares no row'
refused "a gate line in a module of a target of several modules" tests/c_dir/part.rs \
  '//! gate: test host-test,gpu-powervr' \
  'tests/c_dir/part.rs:2: a gate line outside a root tests/<name>.rs or tests/<name>/main.rs declares no row'
refused "every-declared in a tests/<t>/main.rs" tests/c_dir/main.rs '//! gate: test host-test,gpu-powervr every-declared' \
  'tests/c_dir/main.rs:3: every-declared reads the #[test]s of tests/c_dir.rs'
refused "a target declared in tests/<t>.rs and tests/<t>/main.rs" tests/c_dir.rs '//! gate: test host-test,gpu-powervr' \
  'tests/c_dir/main.rs:1: target c_dir has a root at tests/c_dir.rs already'
refused "a kind other than test" tests/a_one.rs '//! gate: clippy host-test,gpu-powervr' \
  "tests/a_one.rs:3: 'clippy host-test,gpu-powervr' is not 'gate: test <features> [every-declared] [also local]'"
refused "a test with no feature set" tests/a_one.rs '//! gate: test' \
  "tests/a_one.rs:3: 'test' is not 'gate: test <features> [every-declared] [also local]'"
refused "two feature sets on one line" tests/a_one.rs '//! gate: test host-test,gpu-powervr host-test,gpu-vivante' \
  "is not 'gate: test <features> [every-declared] [also local]'"
refused "also with nothing after it" tests/a_one.rs '//! gate: test host-test,gpu-powervr also' \
  "'test host-test,gpu-powervr also' is not 'gate: test <features> [every-declared] [also local]'"
refused "every-declared after also" tests/a_one.rs '//! gate: test host-test,gpu-powervr also local every-declared' \
  "is not 'gate: test <features> [every-declared] [also local]'"
refused "a form that is not every-declared" tests/a_one.rs '//! gate: test host-test,gpu-powervr every-test' \
  "is not 'gate: test <features> [every-declared] [also local]'"
refused "an also other than local" tests/a_one.rs '//! gate: test host-test,gpu-powervr also v3d71' \
  "is not 'gate: test <features> [every-declared] [also local]'"
refused "a feature Cargo.toml does not have" tests/a_one.rs '//! gate: test host-test,gpu-powervr,no-such' \
  'tests/a_one.rs:3: not a feature of Cargo.toml: no-such'
refused "a dependency is not a feature" tests/a_one.rs '//! gate: test host-test,gpu-other' \
  'tests/a_one.rs:3: not a feature of Cargo.toml: gpu-other'
refused "no gpu feature" tests/a_one.rs '//! gate: test host-test,report-es2' \
  'tests/a_one.rs:3: a test row'"'"'s features need host-test and exactly one GPU'
refused "two gpu features" tests/a_one.rs '//! gate: test host-test,gpu-powervr,gpu-vivante' \
  'exactly one GPU'
refused "no host-test" tests/a_one.rs '//! gate: test gpu-powervr' 'exactly one GPU'
refused "the same row twice in a file" tests/a_one.rs '//! gate: test host-test,gpu-powervr,report-es2' \
  'tests/a_one.rs:3: tests/a_one.rs declares the row of host-test,gpu-powervr,report-es2 a second time'

# The rows of the check.rows files (--blocks): a block with `row:` is a row,
# in the order of the file, the files by path; `scope: local` is its mark;
# a line that starts with a blank continues the line above it; the fields
# are split by the unit separator.
blk=$tmp/blk
mkdir -p "$blk/t/x" "$blk/t/y" || exit 1
cat > "$blk/t/check.rows" <<'EOF2'
# a row of the tools directory, in the local set
row: tools   a tool's self-test
run: python3 -I t/tool.py --self-test
scope: local
EOF2
cat > "$blk/t/x/check.rows" <<'EOF2'
row: run     x check (its result line)
run: t/x/check.sh 'two words'
  --flag
uses: w:lane r:other
rowkey: key_tree t/x
needs: build/x/in.bin tools/make-in.sh makes it
weight: 3
EOF2
cat > "$blk/t/y/check.rows" <<'EOF2'
row: gen     y == its generator
run: no_board_env bash t/y/gen.sh --check

# a zephyr image row: check.sh's ZEPHYR_WS branch runs it
row: zephyr  y image, -Werror on our C files
run: zephyr_werror_image some_board t/y y-image -DCONFIG_Y=y
EOF2
: > "$blk/t/tool.py"
: > "$blk/t/x/check.sh"
: > "$blk/t/y/gen.sh"
git -C "$blk" init -q && git -C "$blk" add t || exit 1
us=$'\x1f'
want="row${us}t/check.rows${us}tools   a tool's self-test${us}local${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}python3${us}-I${us}t/tool.py${us}--self-test
row${us}t/x/check.rows${us}run     x check (its result line)${us}${us}w:lane r:other${us}key_tree t/x${us}build/x/in.bin${us}tools/make-in.sh makes it${us}${us}${us}3${us}${us}${us}t/x/check.sh${us}two words${us}--flag
row${us}t/y/check.rows${us}gen     y == its generator${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}no_board_env${us}bash${us}t/y/gen.sh${us}--check
zephyr${us}t/y/check.rows${us}zephyr  y image, -Werror on our C files${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}zephyr_werror_image${us}some_board${us}t/y${us}y-image${us}-DCONFIG_Y=y"
got=$(cd "$blk" && python3 -I "$tool" --blocks 2> "$tmp/err")
if [ "$got" = "$want" ]; then
  ok "--blocks: the rows by file and in the file's order, a continued line, the local mark, the words as the shell splits them, a zephyr-kind row marked zephyr (check.sh's ZEPHYR_WS branch)"
else
  bad "--blocks on the stand-in rows"
  diff <(echo "$want" | tr "$us" '|') <(echo "$got" | tr "$us" '|')
  cat "$tmp/err"
fi
# a row made for the readers of a lane (its branch names the lane; check.sh
# plans it before the lane's first reader), `quick: no` in a check.rows
# file, and `@tree/` in a word, which is this directory
mkdir -p "$tmp/forr/t" && printf '%s\n' 'row: gen     the table' 'run: true --make' 'uses: w:other w:table' \
  'for-readers: table' '' 'row: check   a reader' 'run: env TABLE=@tree/build/table true' 'uses: r:table' 'quick: no' \
  > "$tmp/forr/t/check.rows" && git -C "$tmp/forr" init -q && git -C "$tmp/forr" add t || exit 1
got=$(cd "$tmp/forr" && python3 -I "$tool" --blocks 2> "$tmp/err")
[ "$got" = "for:table${us}t/check.rows${us}gen     the table${us}${us}w:other w:table${us}${us}${us}${us}${us}${us}${us}${us}${us}true${us}--make
row${us}t/check.rows${us}check   a reader${us}${us}r:table${us}${us}${us}${us}${us}no${us}${us}${us}${us}env${us}TABLE=$(cd "$tmp/forr" && pwd -P)/build/table${us}true" ] &&
  ok "--blocks: a row made for the readers of a lane is marked for:<lane>; quick: no in a check.rows file; @tree/ is the checkout's path" ||
  { bad "a for-readers row, quick and @tree/: $(tr "$us" '|' <<<"$got")"; cat "$tmp/err"; }
# suite blocks: one line each, before the rows, in the order of the blocks;
# a set that is not Cargo.toml's, lacks host-test or is declared twice is
# refused
mkdir -p "$tmp/suite/t" && printf '%s\n' '[features]' 'host-test = []' 'gpu-powervr = []' 'gpu-vivante = []' 'shaderc-online = []' \
  > "$tmp/suite/Cargo.toml" && printf '%s\n' 'suite: host-test,gpu-vivante' '' 'row: check   a row' 'run: true' '' \
  'suite: host-test,gpu-powervr,shaderc-online' 'also: local' > "$tmp/suite/t/check.rows" &&
  git -C "$tmp/suite" init -q && git -C "$tmp/suite" add t Cargo.toml || exit 1
got=$(cd "$tmp/suite" && python3 -I "$tool" --blocks 2> "$tmp/err")
[ "$got" = "suite${us}t/check.rows${us}host-test,gpu-vivante${us}
suite${us}t/check.rows${us}host-test,gpu-powervr,shaderc-online${us}local
row${us}t/check.rows${us}check   a row${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}true" ] &&
  ok "--blocks: the suite blocks first, in their order, with also: local" ||
  { bad "suite blocks: $(tr "$us" '|' <<<"$got")"; cat "$tmp/err"; }
suite_refused() {
  printf '%b' "$2" > "$tmp/suite/t/check.rows"
  if (cd "$tmp/suite" && python3 -I "$tool" --blocks > "$tmp/out" 2> "$tmp/err"); then
    bad "$1: accepted"
  elif grep -qF -- "$3" "$tmp/err"; then
    ok "$1: refused"
  else
    bad "$1: refused for another reason"; cat "$tmp/err"
  fi
}
suite_refused "a suite of an unknown feature" 'suite: host-test,gpu-none\n' "t/check.rows:1: not a feature of Cargo.toml: gpu-none"
suite_refused "a suite without host-test" 'suite: gpu-powervr\n' "t/check.rows:1: a suite's features need host-test and exactly one GPU"
suite_refused "a suite declared twice" 'suite: host-test,gpu-powervr\n\nsuite: host-test,gpu-powervr\n' \
  "t/check.rows:3: the suite of host-test,gpu-powervr is declared a second time"
suite_refused "a suite with a row's key" 'suite: host-test,gpu-powervr\nrun: true\n' "t/check.rows:1: a suite block is"
# `tests:` names the root test targets the row runs; a word that is no
# target's name is refused
mkdir -p "$tmp/tst/t" && printf '%s\n' 'row: test    a corpus' 'run: true' 'tests: a_corpus b_corpus' \
  > "$tmp/tst/t/check.rows" && git -C "$tmp/tst" init -q && git -C "$tmp/tst" add t || exit 1
got=$(cd "$tmp/tst" && python3 -I "$tool" --blocks 2> "$tmp/err")
[ "$got" = "row${us}t/check.rows${us}test    a corpus${us}${us}${us}${us}${us}${us}${us}${us}${us}a_corpus b_corpus${us}${us}true" ] &&
  ok "--blocks: tests: is the row's test targets" || { bad "tests: $(tr "$us" '|' <<<"$got")"; cat "$tmp/err"; }
# `plan-if:` is the row's thirteenth field; `needs:` given twice is two
# files and two texts, each pair in its place (the record separator
# between them), and an alternative (a|b) stays in its word
rs=$'\x1e'
mkdir -p "$tmp/pif/t" "$tmp/pif/tools" && echo 'ROW_PATHS[SOME]=x' > "$tmp/pif/tools/check.sh" && printf '%s\n' 'row: run     a row of some hosts' 'run: true' 'plan-if: test -d some/tree' \
  'needs: a/first how the first is made' 'needs: $SOME/b|c/d how the second is made' \
  > "$tmp/pif/t/check.rows" && git -C "$tmp/pif" init -q && git -C "$tmp/pif" add t || exit 1
got=$(cd "$tmp/pif" && python3 -I "$tool" --blocks 2> "$tmp/err")
[ "$got" = "row${us}t/check.rows${us}run     a row of some hosts${us}${us}${us}${us}a/first${rs}\$SOME/b|c/d${us}how the first is made${rs}how the second is made${us}${us}${us}${us}${us}test -d some/tree${us}true" ] &&
  ok "--blocks: plan-if: and a second needs:" || { bad "plan-if and needs: $(tr "$us$rs" '|^' <<<"$got")"; cat "$tmp/err"; }
# `kind: none`: the label is the whole `row:` line, without a kind
mkdir -p "$tmp/nokind/t" && printf 'row: t fmt --check\nkind: none\nrun: true --check\nscope: local\n' > "$tmp/nokind/t/check.rows" &&
  git -C "$tmp/nokind" init -q && git -C "$tmp/nokind" add t || exit 1
got=$(cd "$tmp/nokind" && python3 -I "$tool" --blocks 2> "$tmp/err")
[ "$got" = "row${us}t/check.rows${us}t fmt --check${us}local${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}true${us}--check" ] &&
  ok "--blocks: with 'kind: none' a label has no kind" || { bad "a row with 'kind: none': $(tr "$us" '|' <<<"$got")"; cat "$tmp/err"; }
# YAKOGL_CHECK_ROWS_AT: the rows and gate lines of a commit, not of
# the work tree (check.sh lists its merge base's rows with it).
git -C "$blk" -c user.name=selftest -c user.email=selftest@invalid commit -q -m base || exit 1
sed -i 's/^weight: 3$/weight: 4/; s/^row: run     x check/row: run     x check, renamed/' "$blk/t/x/check.rows"
at=$(cd "$blk" && YAKOGL_CHECK_ROWS_AT=HEAD python3 -I "$tool" --blocks 2> "$tmp/err")
now=$(cd "$blk" && python3 -I "$tool" --blocks 2> "$tmp/err")
if [ "$at" = "$want" ] && [ "$now" != "$want" ] && grep -qF "x check, renamed (its result line)${us}" <<<"$now"; then
  ok "YAKOGL_CHECK_ROWS_AT: the rows of the commit; without it, the work tree's"
else
  bad "YAKOGL_CHECK_ROWS_AT: the rows of the commit are not read"
  cat "$tmp/err"
fi
if (cd "$blk" && YAKOGL_CHECK_ROWS_AT=no-such-rev python3 -I "$tool" --blocks > "$tmp/out" 2> "$tmp/err"); then
  bad "YAKOGL_CHECK_ROWS_AT: a name that is no commit is accepted"
else
  grep -q 'is not a commit' "$tmp/err" && ok "YAKOGL_CHECK_ROWS_AT: a name that is no commit is refused" ||
    { bad "YAKOGL_CHECK_ROWS_AT: refused without saying why"; cat "$tmp/err"; }
fi
# the gate lines of a commit (test rows), as the default listing reads them
cp "$tree/Cargo.toml" "$blk/" && mkdir -p "$blk/tests" &&
  echo '//! gate: test host-test,gpu-powervr' > "$blk/tests/a.rs" && git -C "$blk" add Cargo.toml tests/a.rs &&
  git -C "$blk" -c user.name=selftest -c user.email=selftest@invalid commit -q -m tests || exit 1
echo '//! gate: test host-test,gpu-vivante' >> "$blk/tests/a.rs"
got=$(cd "$blk" && YAKOGL_CHECK_ROWS_AT=HEAD python3 -I "$tool" 2> "$tmp/err")
[ "$got" = "test	host-test,gpu-powervr	a	plain	" ] && ok "YAKOGL_CHECK_ROWS_AT: the gate lines of the commit" ||
  { bad "YAKOGL_CHECK_ROWS_AT: the gate lines are not the commit's: $got"; cat "$tmp/err"; }
# block_refused <what> <check.rows text> <reason>: the stand-in rows with a
# file t/z/check.rows of <text> are refused by --blocks, nothing is printed
block_refused() {
  local t=$tmp/blkref
  rm -rf "$t" && mkdir -p "$t" && cp -a "$blk/t" "$t/" && mkdir -p "$t/t/z" || exit 1
  git -C "$t" init -q && git -C "$t" add t || exit 1
  printf '%b' "$2" > "$t/t/z/check.rows"
  git -C "$t" add t/z/check.rows || exit 1
  if (cd "$t" && python3 -I "$tool" --blocks > "$tmp/out" 2> "$tmp/err"); then
    bad "$1: accepted"
  elif [ -s "$tmp/out" ]; then
    bad "$1: refused, but rows were printed"
  elif grep -qF -- "$3" "$tmp/err"; then
    ok "$1: refused"
  else
    bad "$1: refused without saying '$3'"
    cat "$tmp/err"
  fi
}
block_refused "a key a row does not have" 'row: tools   z\nrun: true\nreads: z\n' "t/z/check.rows:3: 'reads: z' is not a key"
block_refused "a row without run" 'row: tools   z\n' 't/z/check.rows:1: a row without'
block_refused "a label without its kind" 'row: z check\nrun: true\n' "t/z/check.rows:1: 'z check' is not a kind padded to eight columns"
block_refused "a kind not padded to eight columns" 'row: tools z\nrun: true\n' "is not a kind padded to eight columns"
block_refused "a zephyr kind not padded to eight columns" 'row: zephyr z image\nrun: true\n' "is not a kind padded to eight columns"
block_refused "a kind other than none" 'row: z check\nkind: tools\nrun: true\n' "t/z/check.rows:2: 'kind:' is 'none'"
block_refused "a label declared twice" "row: tools   a tool's self-test\nrun: true\n" "is declared a second time"
block_refused "a command the shell cannot split" "row: tools   z\nrun: echo 'open\n" 't/z/check.rows:2: the command does not split'
block_refused "a program path that is not tracked" 'row: tools   z\nrun: t/z/missing.sh\n' "t/z/check.rows:2: 't/z/missing.sh' is not a tracked file"
block_refused "a lane that is not w:NAME or r:NAME" 'row: tools   z\nrun: true\nuses: lane\n' 't/z/check.rows:3: a lane is w:NAME or r:NAME'
block_refused "a rowkey without its key function" 'row: tools   z\nrun: true\nrowkey: t/z\n' 't/z/check.rows:3: a rowkey starts with a key_* function'
block_refused "needs without how" 'row: tools   z\nrun: true\nneeds: build/z\n' "t/z/check.rows:3: 'needs:' is a file and how to make it"
block_refused "a path the gate does not know, in a needed file" 'row: zephyr  z\nrun: true\nneeds: $NOPE/a set NOPE\n' \
  "t/z/check.rows:1: the row 'zephyr  z' names '\$NOPE', not a path of the gate"
block_refused "a '\$' in plan-if" 'row: tools   z\nrun: true\nplan-if: test -d $KNOWN\n' "t/z/check.rows:3: a '\$' in 'plan-if:'"
block_refused "gap-unless in a check.rows file" 'row: tools   z\nrun: true\ngap-unless: true\n' \
  "t/z/check.rows:3: 'gap-unless:' is a key of a script's header row"
block_refused "tests that is not a target's name" 'row: test    z\nrun: true\ntests: tests/z.rs\n' \
  "t/z/check.rows:3: 'tests:' is the names of root test targets"
block_refused "for-readers of a lane the row does not write" 'row: gen     z\nrun: true\nuses: r:lane\nfor-readers: lane\n' \
  "t/z/check.rows:4: 'for-readers:' is one lane the row writes"
block_refused "for-readers with a scope" 'row: gen     z\nrun: true\nuses: w:lane\nfor-readers: lane\nscope: local\n' \
  "t/z/check.rows:5: 'scope:' in a row made for the readers of a lane"
block_refused "two rows for the readers of one lane" \
  'row: gen     z\nrun: true\nuses: w:lane\nfor-readers: lane\n\nrow: gen     z2\nrun: true\nuses: w:lane\nfor-readers: lane\n' \
  "t/z/check.rows:9: a second row for the readers of lane lane"
block_refused "a weight that is not a count" 'row: tools   z\nrun: true\nweight: 0\n' "t/z/check.rows:3: a weight is a count of cores"
block_refused "a scope other than local" 'row: tools   z\nrun: true\nscope: tools\n' "t/z/check.rows:3: 'scope:' is 'local'"
block_refused "a block that is neither a row nor a suite" 'scope: local\n' "t/z/check.rows:1: a block without 'row:' or 'suite:' declares nothing"
block_refused "a continued line first in a block" '  run: true\nrow: tools   z\n' 't/z/check.rows:1: a continued line with no line above it'

# `$NAME` in a needed file, its text or a command word is one of the
# `ROW_PATHS[NAME]=` lines of tools/check.sh, or the row is refused by name.
# paths_case <what> <reason, empty when the row is accepted> <row's lines>
paths_case() {
  local t=$tmp/rowpaths out
  rm -rf "$t" && mkdir -p "$t/t" "$t/tools" || exit 1
  printf '%s\n' '# ROW_PATHS[COMMENT]=x' 'ROW_PATHS[KNOWN]=${KNOWN-}' > "$t/tools/check.sh"
  printf '%b' "row: tools   z\\n$3" > "$t/t/check.rows"
  git -C "$t" init -q && git -C "$t" add t tools || exit 1
  if out=$(cd "$t" && python3 -I "$tool" --blocks 2> "$tmp/err"); then
    [ -z "$2" ] && [ -n "$out" ] && ok "a row's paths: $1" || bad "a row's paths: $1: accepted"
  elif [ -n "$2" ] && [ -z "$out" ] && grep -qF -- "$2" "$tmp/err"; then
    ok "a row's paths: $1: refused"
  else
    bad "a row's paths: $1"
    cat "$tmp/err"
  fi
}
paths_case "a known name in the file, its text and a word" "" 'run: true -DA=$KNOWN/a\nneeds: $KNOWN/a set $KNOWN\n'
paths_case "a shell's own variables in a command word" "" "run: sh -c 'for t in a; do echo \$t \$1 \${TMPDIR:-/tmp}; done'\n"
paths_case "an unknown name in a needed file" "names '\$NOPE', not a path of the gate (tools/check.sh's ROW_PATHS: KNOWN)" \
  'run: true\nneeds: $NOPE/a set it\n'
paths_case "an unknown name in a second needed file" "names '\$NOPE'," 'run: true\nneeds: a how\nneeds: b|$NOPE/a how\n'
paths_case "an unknown name in a command word" "names '\$NOPE'," 'run: true -DA=$NOPE/a\n'
paths_case "a longer name that starts with a known one" "names '\$KNOWN_TOO'," 'run: true\nneeds: $KNOWN_TOO/a how\n'
paths_case "a known name in braces in a needed file, which nothing replaces" "names '\$'," 'run: true\nneeds: ${KNOWN}/a how\n'
paths_case "a name only a comment of check.sh has" "names '\$COMMENT'," 'run: true\nneeds: $COMMENT/a how\n'

# The rows of the scripts' headers (--blocks): `# gate-row: ` and a line of
# a check.rows file, in the header of the script the row runs; read as the
# check.rows files are, the script in the path field, in the order of the
# paths. The fixtures
# are written with `GR:` for the prefix (hdr_write), so that no line of
# this file starts with it: this file declares no row.
# hdr_write <file> <text>: <text> with each line's leading GR: made the prefix
hdr_write() {
  printf '%b' "$2" | sed 's/^GR:/# gate-row:/' > "$1"
}
hdr=$tmp/hdr
mkdir -p "$hdr/t/y" || exit 1
printf 'row: tools   c row\nrun: true\n' > "$hdr/t/check.rows"
hdr_write "$hdr/t/a.sh" '#!/bin/sh\n# SPDX-License-Identifier: Apache-2.0\n#\n# what the rows check\nGR: row: tools   a self-test\nGR: run: no_board_env bash t/a.sh\nGR:   --self-test\nGR: # a comment inside the block\nGR: uses: w:lane\n#\nGR: row: tools   a second row\nGR: run: t/a.sh --check\nGR: scope: local\n\n# the header goes on past a blank line\nset -u\n'
hdr_write "$hdr/t/y/b.py" '#!/usr/bin/env python3\nGR: row: gen     b == its table\nGR: run: python3 -I t/y/b.py --check\n"""b"""\n'
hdr_write "$hdr/t/y/c.sh" '#!/bin/sh\nGR:row: tools   no blank after the prefix, still a line\nGR:run: t/y/c.sh\n#\n#   # gate-row: row: tools   not at the start of the line, no row\n'
hdr_write "$hdr/t/y/d.sh" '#!/bin/sh\nGR: row: gen     d, a gap unless its probe passes, not in --quick\nGR: run: t/y/d.sh\nGR: gap-unless: t/y/d.sh --probe\nGR: quick: no\n'
git -C "$hdr" init -q && git -C "$hdr" add t || exit 1
want="row${us}t/a.sh${us}tools   a self-test${us}${us}w:lane${us}${us}${us}${us}${us}${us}${us}${us}${us}no_board_env${us}bash${us}t/a.sh${us}--self-test
row${us}t/a.sh${us}tools   a second row${us}local${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}t/a.sh${us}--check
row${us}t/check.rows${us}tools   c row${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}true
row${us}t/y/b.py${us}gen     b == its table${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}python3${us}-I${us}t/y/b.py${us}--check
row${us}t/y/c.sh${us}tools   no blank after the prefix, still a line${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}t/y/c.sh
row${us}t/y/d.sh${us}gen     d, a gap unless its probe passes, not in --quick${us}${us}${us}${us}${us}${us}t/y/d.sh --probe${us}no${us}${us}${us}${us}t/y/d.sh"
got=$(cd "$hdr" && python3 -I "$tool" --blocks 2> "$tmp/err")
if [ "$got" = "$want" ]; then
  ok "--blocks: the rows of the scripts' headers, read as check.rows blocks"
else
  bad "--blocks on the stand-in headers"
  diff <(echo "$want") <(echo "$got") | tr "$us" '|'
  cat "$tmp/err"
fi
git -C "$hdr" -c user.name=selftest -c user.email=selftest@invalid commit -q -m base || exit 1
sed -i 's/a second row/a second row, renamed/' "$hdr/t/a.sh"
at=$(cd "$hdr" && YAKOGL_CHECK_ROWS_AT=HEAD python3 -I "$tool" --blocks 2> "$tmp/err")
now=$(cd "$hdr" && python3 -I "$tool" --blocks 2> "$tmp/err")
[ "$at" = "$want" ] && grep -qF "a second row, renamed${us}" <<<"$now" &&
  ok "YAKOGL_CHECK_ROWS_AT: the headers of the commit; without it, the work tree's" ||
  { bad "YAKOGL_CHECK_ROWS_AT: the headers of the commit are not read"; cat "$tmp/err"; }
git -C "$hdr" checkout -q -- t/a.sh

# header_refused <what> <text of t/r.sh, GR: for the prefix> <reason>
header_refused() {
  local t=$tmp/hdrref
  rm -rf "$t" && mkdir -p "$t" && cp -a "$hdr/t" "$t/" || exit 1
  hdr_write "$t/t/r.sh" "$2"
  git -C "$t" init -q && git -C "$t" add t || exit 1
  if (cd "$t" && python3 -I "$tool" --blocks > "$tmp/out" 2> "$tmp/err"); then
    bad "$1: accepted"
  elif [ -s "$tmp/out" ]; then
    bad "$1: refused, but rows were printed"
  elif grep -qF -- "$3" "$tmp/err"; then
    ok "$1: refused"
  else
    bad "$1: refused without saying '$3'"
    cat "$tmp/err"
  fi
}
header_refused "a header: a key a row does not have" 'GR: row: tools   r\nGR: run: t/r.sh\nGR: reads: z\n' \
  "t/r.sh:3: 'reads: z' is not a key"
header_refused "a header: a row without run" '#!/bin/sh\nGR: row: tools   r\n' 't/r.sh:2: a row without'
header_refused "a header: a label declared in a check.rows file too" 'GR: row: tools   c row\nGR: run: t/r.sh\n' \
  "the row 'tools   c row' is declared a second time"
header_refused "a header: a block that is not a row" '#!/bin/sh\nGR: scope: local\n' \
  "t/r.sh:2: a block without 'row:' or 'suite:' declares nothing"
header_refused "a header: a command that does not run the script" 'GR: row: tools   r\nGR: run: t/a.sh\n' \
  't/r.sh:2: the command does not run t/r.sh'
header_refused "a header: quick other than no" 'GR: row: tools   r\nGR: run: t/r.sh\nGR: quick: yes\n' \
  "t/r.sh:3: 'quick:' is 'no'"
header_refused "a header: a gap-unless word with a blank" "GR: row: tools   r\nGR: run: t/r.sh\nGR: gap-unless: t/r.sh 'a b'\n" \
  't/r.sh:3: a gap-unless command is words without blanks or quotes'
header_refused "a header: a gap-unless program that is not tracked" 'GR: row: tools   r\nGR: run: t/r.sh\nGR: gap-unless: t/missing.sh\n' \
  "t/r.sh:3: 't/missing.sh' is not a tracked file"
header_refused "a header: a line below the header" '#!/bin/sh\nset -u\nGR: row: tools   r\nGR: run: t/r.sh\n' \
  "t/r.sh:3: a '# gate-row:' line below the file's header declares no row"
header_refused "a header: rows-from without {} in its label" \
  'GR: row: tools   r\nGR: run: t/r.sh {}\nGR: rows-from: t/r.sh --list\n' "t/r.sh:1: a rows-from row has '{}' in its label"
header_refused "a header: rows-from without {} in its command" \
  'GR: row: tools   r {}\nGR: run: t/r.sh\nGR: rows-from: t/r.sh --list\n' "t/r.sh:1: a rows-from row has '{}' in its label and in its command"
header_refused "a header: a rows-from command that does not run the script" \
  'GR: row: tools   r {}\nGR: run: t/r.sh {}\nGR: rows-from: t/a.sh --list\n' 't/r.sh:3: the rows-from command does not run t/r.sh'
header_refused "a header: a rows-from word with a blank" \
  "GR: row: tools   r {}\nGR: run: t/r.sh {}\nGR: rows-from: t/r.sh 'a b'\n" 't/r.sh:3: a rows-from command is words without blanks or quotes'
block_refused "plan-if with quotes" 'row: run     z\nrun: true\nplan-if: sh -c "true"\n' \
  "t/z/check.rows:3: a plan-if command is words without blanks or quotes"
block_refused "rows-from in a check.rows file" 'row: tools   z {}\nrun: true {}\nrows-from: true\n' \
  "t/z/check.rows:3: 'rows-from:' is a key of a script's header row"
# rows-from: a row for each word the command prints, the word in the label
# and the command and the block's other keys in each; when the command
# fails, one row that runs it, labelled by the script's name and its
# arguments; no word at all, or a word twice, is refused
rf=$tmp/rowsfrom
rm -rf "$rf" && mkdir -p "$rf/t" && cp -a "$hdr/t/check.rows" "$rf/t/" || exit 1
hdr_write "$rf/t/g.sh" 'GR: row: tools   g check {}\nGR: run: no_board_env sh t/g.sh --check {}\nGR: rows-from: sh t/g.sh --list\nGR: uses: w:lane\n'
cat >> "$rf/t/g.sh" <<'EOF'
[ "${1-}" = --list ] || exit 0
: > t/ran
[ ! -e t/fail ] || { echo "the list cannot be made" >&2; exit 3; }
[ ! -e t/none ] || exit 0
echo a
echo 'b c'
[ ! -e t/twice ] || echo a
EOF
git -C "$rf" init -q && git -C "$rf" add t || exit 1
rf_row() { printf 'row%st/g.sh%s%s%s%sw:lane%s%s%s%s%s%s%s%s%s%s' "$us" "$us" "$1" "$us" "$us" "$us" "$us" "$us" "$us" "$us" "$us" "$us" "$us" "$us" "$2"; }
want="row${us}t/check.rows${us}tools   c row${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}true
$(rf_row 'tools   g check a' "no_board_env${us}sh${us}t/g.sh${us}--check${us}a")
$(rf_row 'tools   g check b' "no_board_env${us}sh${us}t/g.sh${us}--check${us}b")
$(rf_row 'tools   g check c' "no_board_env${us}sh${us}t/g.sh${us}--check${us}c")"
got=$(cd "$rf" && python3 -I "$tool" --blocks 2> "$tmp/err")
[ "$got" = "$want" ] && ok "rows-from: a row for each word the command prints, with the block's keys" ||
  { bad "rows-from: the rows of the words"; diff <(echo "$want") <(echo "$got") | tr "$us" '|'; cat "$tmp/err"; }
touch "$rf/t/fail"
want="row${us}t/check.rows${us}tools   c row${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}true
$(rf_row 'tools   g.sh --list' "sh${us}t/g.sh${us}--list")"
got=$(cd "$rf" && python3 -I "$tool" --blocks 2> "$tmp/err")
[ "$got" = "$want" ] && ok "rows-from: a command that fails is one row that runs it" ||
  { bad "rows-from: a failing command"; diff <(echo "$want") <(echo "$got") | tr "$us" '|'; cat "$tmp/err"; }
rm "$rf/t/fail"
touch "$rf/t/none"
if (cd "$rf" && python3 -I "$tool" --blocks > "$tmp/out" 2> "$tmp/err"); then
  bad "rows-from: a command that prints no word is accepted"
elif [ ! -s "$tmp/out" ] && grep -qF 't/g.sh:3: the rows-from command printed no word' "$tmp/err"; then
  ok "rows-from: a command that prints no word is refused"
else
  bad "rows-from: no word, refused without its reason"; cat "$tmp/err"
fi
rm "$rf/t/none"
touch "$rf/t/twice"
if (cd "$rf" && python3 -I "$tool" --blocks > "$tmp/out" 2> "$tmp/err"); then
  bad "rows-from: a word printed twice is accepted"
elif [ ! -s "$tmp/out" ] && grep -qF "the row 'tools   g check a' is declared a second time" "$tmp/err"; then
  ok "rows-from: a word printed twice is refused"
else
  bad "rows-from: a word twice, refused without its reason"; cat "$tmp/err"
fi
rm "$rf/t/twice"
# This tree. The plans are made with no dependency layout and no narrowed
# configuration, so the rows are the script's own.
unset YAKOGL_CHECK_CONFIGS YAKOGL_CHECK_NO_CLIPPY
export CONNECTED_DEPS_DIR=$top/build/check/no-layout
if ! rows=$(python3 -I "$tool" 2> "$tmp/err"); then
  bad "this tree's gate lines are refused"
  cat "$tmp/err"
elif [ -z "$rows" ]; then
  bad "this tree declares no row: the collector reads nothing"
else
  ok "this tree's gate lines: $(printf '%s\n' "$rows" | wc -l) row(s)"
  # plan_line <features> <target> <form>
  plan_line() {
    if [ "$3" = every-declared ]; then
      printf 'plan  test    %s (tests/%s.rs, every declared test)' "$1" "$2"
    elif [ -f "tests/$2/main.rs" ]; then
      printf 'plan  test    %s (tests/%s/main.rs)' "$1" "$2"
    else
      printf 'plan  test    %s (tests/%s.rs)' "$1" "$2"
    fi
  }
  full=$(YAKOGL_CHECK_PLAN=1 tools/check.sh 2>&1 | sed 's/\x1b\[[0-9;]*m//g')
  missing=$(printf '%s\n' "$rows" | while IFS=$'\t' read -r _ f t form _; do
    grep -qxF "$(plan_line "$f" "$t" "$form")" <<<"$full" || echo "  $(plan_line "$f" "$t" "$form")"
  done)
  if [ -z "$missing" ]; then
    ok "every declared row is in the full plan once, with its label"
  else
    bad "declared rows the full plan does not have:"
    printf '%s\n' "$missing"
  fi
  twice=$(printf '%s\n' "$rows" | while IFS=$'\t' read -r _ f t form _; do
    n=$(printf '%s\n' "$full" | grep -cxF "$(plan_line "$f" "$t" "$form")")
    [ "$n" -le 1 ] || echo "  $(plan_line "$f" "$t" "$form"): $n times"
  done)
  [ -z "$twice" ] && ok "no declared row is also a row of check.sh" ||
    { bad "a declared row is planned more than once (check.sh still has it):"; printf '%s\n' "$twice"; }
  # A change of the first declaring file plans that file's rows (which rows
  # a change skips is the reads record's: tools/check_reads_selftest.sh).
  first=$(head -1 <<<"$rows" | cut -f3)
  changed=$(YAKOGL_CHECK_PATHS=tests/$first.rs YAKOGL_CHECK_PLAN=1 tools/check.sh --changed HEAD 2>&1 |
    sed 's/\x1b\[[0-9;]*m//g')
  missing=$(printf '%s\n' "$rows" | awk -F'\t' -v t="$first" '$3 == t' | while IFS=$'\t' read -r _ f t form _; do
    grep -qxF "$(plan_line "$f" "$t" "$form")" <<<"$changed" || echo "  $(plan_line "$f" "$t" "$form")"
  done)
  [ -z "$missing" ] && ok "a change of tests/$first.rs plans its rows" ||
    { bad "a change of tests/$first.rs does not plan:"; printf '%s\n' "$missing"; }
fi

# needs_missing and row_paths (tools/check.sh): the gap of a row whose
# needed file is missing. One file; several, each needed (a,b); one of
# several (a|b), the gap naming the first; two needs with their own texts,
# the first missing one the gap; `$NAME` the gate's path of that name.
needs_fns=$(sed -n '/^needs_missing() {$/,/^}$/p; /^row_paths() {$/,/^}$/p' tools/check.sh tools/gate/*.sh)
if [ "$(grep -c '^}$' <<<"$needs_fns")" != 2 ]; then
  bad "needs_missing and row_paths are not functions of tools/check.sh"
else
  nd=$tmp/needs
  mkdir -p "$nd/ws" && : > "$nd/a" && : > "$nd/ws/v" || exit 1
  # needs_case <what> <needs> <hows> <the gap's text, empty when none is missing>
  needs_case() {
    local got
    got=$(cd "$nd" && bash -c "set -u; declare -A ROW_PATHS=([WS]=$nd/ws [NONE]=)
$needs_fns
"'if needs_missing "$1" "$2"; then printf %s "$NEEDS_MISSING"; fi' _ "$2" "$3")
    [ "$got" = "$4" ] && ok "needs: $1" || bad "needs: $1: '$got', not '$4'"
  }
  rs=$'\x1e'
  needs_case "a file that is there" a "how a" ""
  needs_case "a missing file" b "how b" "b is missing (how b)"
  needs_case "two files, the second missing" a,b "how" "b is missing (how)"
  needs_case "one of two is enough" 'b|a' "how" ""
  needs_case "neither of two: the first is named" 'b|c' "how" "b is missing (how)"
  needs_case "two needs, the second missing, with its own text" "a${rs}b|c" "how a${rs}how b" "b is missing (how b)"
  needs_case "two needs, the first missing wins" "c${rs}b" "how c${rs}how b" "c is missing (how c)"
  needs_case "a path of the gate" '$WS/v' "set WS" ""
  needs_case "a path of the gate, missing, in the file and the text" '$WS/w' "under '\$WS'" "$nd/ws/w is missing (under '$nd/ws')"
  needs_case "an empty path of the gate" '$NONE/v' "set NONE" "/v is missing (set NONE)"
fi

# the tree key row: the label of check.sh's --tree-key-scan mode
# (TREE_KEY_ROW) is the label of the row tools/check.rows declares
tree_key_row=$(sed -n 's/^TREE_KEY_ROW="\(.*\)"$/\1/p' tools/check.sh tools/gate/*.sh)
[ -n "$tree_key_row" ] && grep -qxF "row: $tree_key_row" tools/check.rows &&
  ok "the tree key row is declared with the label of --tree-key-scan" ||
  bad "tools/check.rows does not declare the row TREE_KEY_ROW names: '$tree_key_row'"

# cargo_test_judged (tools/check.sh), the command of a header row whose
# script judges the output of its tests: the judge reads cargo_test's
# output on stdin and its status in CARGO_TEST_STATUS, the row's output and
# status are the judge's, and the row's fd 3 is the judge's. cargo_test is a
# stand-in here: no cargo runs.
judged=$(sed -n '/^cargo_test_judged() {$/,/^}$/p' tools/check.sh tools/gate/*.sh)
if [ -z "$judged" ]; then
  bad "cargo_test_judged is not a function of tools/check.sh"
else
  cat > "$tmp/judge.sh" <<'EOF'
#!/bin/sh
echo "status $CARGO_TEST_STATUS"
sed 's/^/saw: /'
echo note >&3
[ "$CARGO_TEST_STATUS" -eq 0 ] || exit 5
EOF
  chmod +x "$tmp/judge.sh"
  got=$(
    eval "$judged"
    cargo_test() { echo "args: $*"; echo "to stderr" >&2; return "$fake_status"; }
    fake_status=0
    cargo_test_judged "$tmp/judge.sh" -- --lib 3> "$tmp/notes"
    echo "rc $?"
    fake_status=101
    cargo_test_judged "$tmp/judge.sh" -- -p x 3>> "$tmp/notes"
    echo "rc $?"
    cargo_test_judged "$tmp/judge.sh" --lib 3>> "$tmp/notes"
    echo "rc $?"
  )
  want="status 0
saw: args: --libtest --lib
saw: to stderr
rc 0
status 101
saw: args: --libtest -p x
saw: to stderr
rc 5
cargo_test_judged: usage: <judge> -- <cargo_test arguments>
rc 2"
  if [ "$got" = "$want" ] && [ "$(cat "$tmp/notes")" = "note
note" ]; then
    ok "cargo_test_judged: the judge reads the tests' output and status, and decides the row"
  else
    bad "cargo_test_judged does not hand the tests' output and status to the judge"
    diff <(echo "$want") <(echo "$got")
  fi
fi

[ "$fails" -eq 0 ] || { echo "check_rows_selftest: $fails failed"; exit 1; }
echo "check_rows_selftest: all passed"
