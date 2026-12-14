#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: src/* tests/common/** tools/check.rows tools/check.sh tools/check_rows.py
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
//!   gate:   test   host-test,gpu-powervr   also v3d71 local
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
git -C "$tree" init -q && git -C "$tree" add Cargo.toml tests/b_two.rs tests/a_one.rs tests/common/mod.rs || exit 1

want="test	host-test,gpu-powervr,report-es2	a_one	plain	
test	host-test,gpu-vivante,report-es2	b_two	plain	
test	host-test,gpu-powervr	b_two	plain	v3d71 local
test	host-test,vivante-other	b_two	every-declared	
test	host-test,gpu-vivante	b_two	every-declared	local"
got=$(cd "$tree" && python3 -I "$tool" 2> "$tmp/err")
rc=$?
if [ "$rc" -eq 0 ] && [ "$got" = "$want" ]; then
  ok "the rows of the stand-in tree, by path and then in the file's order; untracked and plain comments declare none; the form is never empty, also scopes come last; a feature that turns on one gpu-* feature is the set's GPU"
else
  bad "the rows of the stand-in tree: rc $rc"
  diff <(echo "$want") <(echo "$got")
  cat "$tmp/err"
fi

# --test-blocks: the same rows as --blocks prints a declared row: the label,
# the feature set's scopes (config_scopes of check.sh: by the features'
# names) and those of also, the target in `tests:` and check.sh's function
# for an every-declared row, cargo_test with --test for a plain one
us=$'\x1f'
tb() { printf 'row%stests/%s.rs%s%s%s%s%s%s%s%s%s%s%s%s%s%s%s%s' "$us" "$1" "$us" "$2" "$us" "$3" "$us" "$us" "$us" "$us" "$us" "$us" "$us" "$us" "$4" "$us" "$us" "$us"; }
tbc() { printf 'cargo_test%s--no-fail-fast%s--no-default-features%s--features%s%s%s--test%s%s' "$us" "$us" "$us" "$us" "$1" "$us" "$us" "$2"; }
want="$(tb a_one 'test    host-test,gpu-powervr,report-es2 (tests/a_one.rs)' pvr '')$(tbc host-test,gpu-powervr,report-es2 a_one)
$(tb b_two 'test    host-test,gpu-vivante,report-es2 (tests/b_two.rs)' vivante '')$(tbc host-test,gpu-vivante,report-es2 b_two)
$(tb b_two 'test    host-test,gpu-powervr (tests/b_two.rs)' 'pvr v3d71 local' '')$(tbc host-test,gpu-powervr b_two)
$(tb b_two 'test    host-test,vivante-other (tests/b_two.rs, every declared test)' '' b_two)every_declared_test${us}b_two${us}host-test,vivante-other
$(tb b_two 'test    host-test,gpu-vivante (tests/b_two.rs, every declared test)' 'vivante local' b_two)every_declared_test${us}b_two${us}host-test,gpu-vivante"
got=$(cd "$tree" && python3 -I "$tool" --test-blocks 2> "$tmp/err")
if [ "$got" = "$want" ]; then
  ok "--test-blocks: the test files' rows as declared rows"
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
  'tests/common/mod.rs:2: a gate line outside a root tests/<name>.rs declares no row'
refused "a gate line under src/" src/lib.rs '//! gate: test host-test,gpu-powervr' \
  'src/lib.rs:1: a gate line outside a root tests/<name>.rs declares no row'
refused "a kind other than test" tests/a_one.rs '//! gate: clippy host-test,gpu-powervr' \
  "tests/a_one.rs:3: 'clippy host-test,gpu-powervr' is not 'gate: test <features> [every-declared] [also <scope>...]'"
refused "a test with no feature set" tests/a_one.rs '//! gate: test' \
  "tests/a_one.rs:3: 'test' is not 'gate: test <features> [every-declared] [also <scope>...]'"
refused "two feature sets on one line" tests/a_one.rs '//! gate: test host-test,gpu-powervr host-test,gpu-vivante' \
  "is not 'gate: test <features> [every-declared] [also <scope>...]'"
refused "also with no scope" tests/a_one.rs '//! gate: test host-test,gpu-powervr also' \
  "'test host-test,gpu-powervr also' is not 'gate: test <features> [every-declared] [also <scope>...]'"
refused "every-declared after also" tests/a_one.rs '//! gate: test host-test,gpu-powervr also local every-declared' \
  "is not 'gate: test <features> [every-declared] [also <scope>...]'"
refused "a form that is not every-declared" tests/a_one.rs '//! gate: test host-test,gpu-powervr every-test' \
  "is not 'gate: test <features> [every-declared] [also <scope>...]'"
refused "a scope that is not a word" tests/a_one.rs '//! gate: test host-test,gpu-powervr also V3D' \
  "is not 'gate: test <features> [every-declared] [also <scope>...]'"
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

# The claims of the check.rows files (--scopes): the nearest file above a
# path that claims it decides, the first claiming block of that file wins, a
# file whose blocks do not claim the path passes it up, and a path nobody
# claims is `all`.
own=$tmp/own
mkdir -p "$own/a/b/c" "$own/d" || exit 1
printf '# the whole of a/\nscope: one\n' > "$own/a/check.rows"
printf 'paths: x_* sub/*\nscope: two three\n\nscope: four\n' > "$own/a/b/check.rows"
printf 'paths: only.txt\nscope: five\n' > "$own/a/b/c/check.rows"
printf 'paths: *.md\nscope: six\n' > "$own/check.rows"
git -C "$own" init -q && git -C "$own" add a/check.rows a/b/check.rows a/b/c/check.rows check.rows || exit 1
want="a/f one
a/b/x_y two three
a/b/sub/z/w two three
a/b/other four
a/b/c/only.txt five
a/b/c/else four
d/e.md six
d/e.rs all
a/README.md one"
got=$(cd "$own" && python3 -I "$tool" --scopes a/f a/b/x_y a/b/sub/z/w a/b/other a/b/c/only.txt a/b/c/else d/e.md d/e.rs a/README.md 2> "$tmp/err")
if [ "$got" = "$want" ]; then
  ok "--scopes: the nearest claim decides, the first claiming block of a file, a file that does not claim passes up, no claim is all"
else
  bad "--scopes on the stand-in claims"
  diff <(echo "$want") <(echo "$got")
  cat "$tmp/err"
fi
# claim_refused <what> <check.rows text> <reason>
claim_refused() {
  local t=$tmp/claim
  rm -rf "$t" && mkdir -p "$t/x" || exit 1
  printf '%b' "$2" > "$t/x/check.rows"
  git -C "$t" init -q && git -C "$t" add x/check.rows || exit 1
  if (cd "$t" && python3 -I "$tool" --scopes x/y > "$tmp/out" 2> "$tmp/err"); then
    bad "$1: accepted"
  elif [ -s "$tmp/out" ]; then
    bad "$1: refused, but scopes were printed"
  elif grep -qF -- "$3" "$tmp/err"; then
    ok "$1: refused"
  else
    bad "$1: refused without saying '$3'"
    cat "$tmp/err"
  fi
}
claim_refused "a key other than scope and paths" 'scope: one\nwrites: z\n' "x/check.rows:2: 'writes: z' is not"
claim_refused "a block without scope" 'paths: y\n' 'x/check.rows:1: a block without'
claim_refused "a scope that is not a word" 'scope: One\n' 'x/check.rows:1: a scope is one or more lower-case words'
claim_refused "paths with no glob" 'paths:\nscope: one\n' "x/check.rows:1: 'paths:' names no glob"
claim_refused "a key twice in a block" 'scope: one\nscope: two\n' "x/check.rows:2: 'scope: two' is not"

# The rows of the check.rows files (--blocks): a block with `row:` is a row,
# in the order of the file, the files by path; a row of a script kind
# (tools, gen, run, zephyr) has no scope but `local`, its reads reach it; a line that
# starts with a blank continues the line above it; the fields are split by
# the unit separator.
blk=$tmp/blk
mkdir -p "$blk/t/x" "$blk/t/y" || exit 1
cat > "$blk/t/check.rows" <<'EOF2'
paths: y/*
scope: two

# a row of the tools directory
row: tools   a tool's self-test
run: python3 -I t/tool.py --self-test
reads: t/tool.py
EOF2
cat > "$blk/t/x/check.rows" <<'EOF2'
scope: one

row: run     x check (its result line)
run: t/x/check.sh 'two words'
  --flag
uses: w:lane r:other
rowkey: key_tree t/x
needs: build/x/in.bin tools/make-in.sh makes it
weight: 3
reads: t/x/*
  t/y/*.txt
EOF2
cat > "$blk/t/y/check.rows" <<'EOF2'
# rows only
row: gen     y == its generator
run: no_board_env bash t/y/gen.sh --check
reads: t/y/gen.sh

# a zephyr image row: check.sh's ZEPHYR_WS branch runs it
row: zephyr  y image, -Werror on our C files
run: zephyr_werror_image some_board t/y y-image -DCONFIG_Y=y
reads: t/y/**
EOF2
: > "$blk/t/tool.py"
: > "$blk/t/x/check.sh"
: > "$blk/t/y/gen.sh"
git -C "$blk" init -q && git -C "$blk" add t || exit 1
us=$'\x1f'
want="row${us}t/check.rows${us}tools   a tool's self-test${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}t/tool.py${us}python3${us}-I${us}t/tool.py${us}--self-test
row${us}t/x/check.rows${us}run     x check (its result line)${us}${us}w:lane r:other${us}key_tree t/x${us}build/x/in.bin${us}tools/make-in.sh makes it${us}${us}${us}3${us}${us}${us}t/x/* t/y/*.txt${us}t/x/check.sh${us}two words${us}--flag
row${us}t/y/check.rows${us}gen     y == its generator${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}t/y/gen.sh${us}no_board_env${us}bash${us}t/y/gen.sh${us}--check
zephyr${us}t/y/check.rows${us}zephyr  y image, -Werror on our C files${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}t/y/**${us}zephyr_werror_image${us}some_board${us}t/y${us}y-image${us}-DCONFIG_Y=y"
got=$(cd "$blk" && python3 -I "$tool" --blocks 2> "$tmp/err")
if [ "$got" = "$want" ]; then
  ok "--blocks: the rows by file and in the file's order, a continued line, no scope on a row of a script kind, the words as the shell splits them, a zephyr-kind row marked zephyr (check.sh's ZEPHYR_WS branch), the reads before the command"
else
  bad "--blocks on the stand-in rows"
  diff <(echo "$want" | tr "$us" '|') <(echo "$got" | tr "$us" '|')
  cat "$tmp/err"
fi
# a row made for the readers of a lane (its branch names the lane; check.sh
# plans it before the lane's first reader), `quick: no` in a check.rows
# file, and `@tree/` in a word, which is this directory
mkdir -p "$tmp/forr/t" && printf '%s\n' 'scope: one' '' 'row: gen     the table' 'run: true --make' 'uses: w:other w:table' 'reads: t/**' \
  'for-readers: table' '' 'row: check   a reader' 'run: env TABLE=@tree/build/table true' 'uses: r:table' 'quick: no' \
  > "$tmp/forr/t/check.rows" && git -C "$tmp/forr" init -q && git -C "$tmp/forr" add t || exit 1
got=$(cd "$tmp/forr" && python3 -I "$tool" --blocks 2> "$tmp/err")
[ "$got" = "for:table${us}t/check.rows${us}gen     the table${us}${us}w:other w:table${us}${us}${us}${us}${us}${us}${us}${us}${us}t/**${us}true${us}--make
row${us}t/check.rows${us}check   a reader${us}one${us}r:table${us}${us}${us}${us}${us}no${us}${us}${us}${us}${us}env${us}TABLE=$(cd "$tmp/forr" && pwd -P)/build/table${us}true" ] &&
  ok "--blocks: a row made for the readers of a lane is marked for:<lane>; quick: no in a check.rows file; @tree/ is the checkout's path" ||
  { bad "a for-readers row, quick and @tree/: $(tr "$us" '|' <<<"$got")"; cat "$tmp/err"; }
# suite blocks: one line each, before the rows, in the order of the blocks;
# a set that is not Cargo.toml's, lacks host-test or is declared twice is
# refused
mkdir -p "$tmp/suite/t" && printf '%s\n' '[features]' 'host-test = []' 'gpu-powervr = []' 'gpu-vivante = []' 'shaderc-online = []' \
  > "$tmp/suite/Cargo.toml" && printf '%s\n' 'scope: one' '' 'suite: host-test,gpu-vivante' '' 'row: check   a row' 'run: true' '' \
  'suite: host-test,gpu-powervr,shaderc-online' 'also: local' > "$tmp/suite/t/check.rows" &&
  git -C "$tmp/suite" init -q && git -C "$tmp/suite" add t Cargo.toml || exit 1
got=$(cd "$tmp/suite" && python3 -I "$tool" --blocks 2> "$tmp/err")
[ "$got" = "suite${us}t/check.rows${us}host-test,gpu-vivante${us}
suite${us}t/check.rows${us}host-test,gpu-powervr,shaderc-online${us}local
row${us}t/check.rows${us}check   a row${us}one${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}true" ] &&
  ok "--blocks: the suite blocks first, in their order, with the scopes of also:" ||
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
mkdir -p "$tmp/tst/t" && printf '%s\n' 'scope: one' '' 'row: test    a corpus' 'run: true' 'tests: a_corpus b_corpus' \
  > "$tmp/tst/t/check.rows" && git -C "$tmp/tst" init -q && git -C "$tmp/tst" add t || exit 1
got=$(cd "$tmp/tst" && python3 -I "$tool" --blocks 2> "$tmp/err")
[ "$got" = "row${us}t/check.rows${us}test    a corpus${us}one${us}${us}${us}${us}${us}${us}${us}${us}a_corpus b_corpus${us}${us}${us}true" ] &&
  ok "--blocks: tests: is the row's test targets" || { bad "tests: $(tr "$us" '|' <<<"$got")"; cat "$tmp/err"; }
# `plan-if:` is the row's thirteenth field; `needs:` given twice is two
# files and two texts, each pair in its place (the record separator
# between them), and an alternative (a|b) stays in its word
rs=$'\x1e'
mkdir -p "$tmp/pif/t" && printf '%s\n' 'scope: one' '' 'row: run     a row of some hosts' 'run: true' 'plan-if: test -d some/tree' 'reads: some/tree/**' \
  'needs: a/first how the first is made' 'needs: $SOME/b|c/d how the second is made' \
  > "$tmp/pif/t/check.rows" && git -C "$tmp/pif" init -q && git -C "$tmp/pif" add t || exit 1
got=$(cd "$tmp/pif" && python3 -I "$tool" --blocks 2> "$tmp/err")
[ "$got" = "row${us}t/check.rows${us}run     a row of some hosts${us}${us}${us}${us}a/first${rs}\$SOME/b|c/d${us}how the first is made${rs}how the second is made${us}${us}${us}${us}${us}test -d some/tree${us}some/tree/**${us}true" ] &&
  ok "--blocks: plan-if: and a second needs:" || { bad "plan-if and needs: $(tr "$us$rs" '|^' <<<"$got")"; cat "$tmp/err"; }
# `kind: none`: the label is the whole `row:` line, without a kind
mkdir -p "$tmp/nokind/t" && printf 'row: t fmt --check\nkind: none\nrun: true --check\nscope: all local\n' > "$tmp/nokind/t/check.rows" &&
  git -C "$tmp/nokind" init -q && git -C "$tmp/nokind" add t || exit 1
got=$(cd "$tmp/nokind" && python3 -I "$tool" --blocks 2> "$tmp/err")
[ "$got" = "row${us}t/check.rows${us}t fmt --check${us}all local${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}true${us}--check" ] &&
  ok "--blocks: with 'kind: none' a label has no kind" || { bad "a row with 'kind: none': $(tr "$us" '|' <<<"$got")"; cat "$tmp/err"; }
got=$(cd "$blk" && python3 -I "$tool" --scopes t/x/check.sh t/y/gen.sh t/tool.py 2> "$tmp/err")
[ "$got" = "t/x/check.sh one
t/y/gen.sh two
t/tool.py all" ] && ok "--blocks: a row block claims nothing" || { bad "a row block changes a claim: $got"; cat "$tmp/err"; }
got=$(cd "$blk" && python3 -I "$tool" --claims 2> "$tmp/err")
[ "$got" = "t	y/*	two
t/x	*	one" ] && ok "--claims: one line per claim, the directory, the globs and the scopes" ||
  { bad "--claims on the stand-in rows: $got"; cat "$tmp/err"; }
# YAKOGL_CHECK_ROWS_AT: the rows, claims and gate lines of a commit, not of
# the work tree (check.sh lists its merge base's rows with it).
git -C "$blk" -c user.name=selftest -c user.email=selftest@invalid commit -q -m base || exit 1
sed -i 's/^scope: one$/scope: three/; s/^row: run     x check/row: run     x check, renamed/' "$blk/t/x/check.rows"
at=$(cd "$blk" && YAKOGL_CHECK_ROWS_AT=HEAD python3 -I "$tool" --blocks 2> "$tmp/err")
now=$(cd "$blk" && python3 -I "$tool" --blocks 2> "$tmp/err")
if [ "$at" = "$want" ] && [ "$now" != "$want" ] && grep -qF "x check, renamed (its result line)${us}${us}" <<<"$now"; then
  ok "YAKOGL_CHECK_ROWS_AT: the rows of the commit; without it, the work tree's"
else
  bad "YAKOGL_CHECK_ROWS_AT: the rows of the commit are not read"
  cat "$tmp/err"
fi
[ "$(cd "$blk" && YAKOGL_CHECK_ROWS_AT=HEAD python3 -I "$tool" --claims)" != "$(cd "$blk" && python3 -I "$tool" --claims)" ] &&
  ok "YAKOGL_CHECK_ROWS_AT: the claims of the commit" || bad "YAKOGL_CHECK_ROWS_AT: the claims are the work tree's"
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
# --claim-changes <commit>: the paths whose claim differs between the commit
# and the work tree, with the scopes they had and have; check.sh reaches
# with them what a change of each would. A row block moves no path; a file
# either side refuses is exit 1 (every row).
cc=$tmp/cc
mkdir -p "$cc/a/b" "$cc/c" || exit 1
: > "$cc/a/one.txt"; : > "$cc/a/two.txt"; : > "$cc/a/b/three.txt"; : > "$cc/c/four.txt"
printf 'paths: one.txt\nscope: two\n\nscope: one\n' > "$cc/a/check.rows"
git -C "$cc" init -q && git -C "$cc" add a c &&
  git -C "$cc" -c user.name=selftest -c user.email=selftest@invalid commit -q -m base || exit 1
# claim_case <what> <a/check.rows text> <want>
claim_case() {
  printf '%b' "$2" > "$cc/a/check.rows"
  got=$(cd "$cc" && python3 -I "$tool" --claim-changes HEAD 2> "$tmp/err")
  if [ "$got" = "$3" ]; then ok "--claim-changes, $1"; else
    bad "--claim-changes, $1"; diff <(echo "$3") <(echo "$got"); cat "$tmp/err"; fi
  git -C "$cc" checkout -q -- a/check.rows
}
claim_case "nothing changed: no path" 'paths: one.txt\nscope: two\n\nscope: one\n' ""
claim_case "an added claim: the paths it takes" 'paths: one.txt\nscope: two\n\npaths: b/*\nscope: three\n\nscope: one\n' \
  "a/b/three.txt	one	three"
claim_case "a removed claim: its paths fall to the next one" 'scope: one\n' "a/one.txt	two	one"
claim_case "a moved path: both of its claims" 'paths: two.txt\nscope: two\n\nscope: one\n' \
  "a/one.txt	two	one
a/two.txt	one	two"
claim_case "the whole directory's claim gone: every path of it is all" '# nothing claimed\n' \
  "a/b/three.txt	one	all
a/one.txt	two	all
a/two.txt	one	all"
claim_case "a row block added: no claim changed" \
  'paths: one.txt\nscope: two\n\nscope: one\n\nrow: tools   a row\nrun: true\n' ""
printf 'scope: One\n' > "$cc/a/check.rows"
if (cd "$cc" && python3 -I "$tool" --claim-changes HEAD > "$tmp/out" 2> "$tmp/err"); then
  bad "--claim-changes: a refused file is accepted"
elif [ ! -s "$tmp/out" ] && grep -q 'a/check.rows:1: a scope is one or more lower-case words' "$tmp/err"; then
  ok "--claim-changes: a file the collector refuses is exit 1 with its reason (every row)"
else
  bad "--claim-changes: a refused file without its reason"; cat "$tmp/err"
fi
git -C "$cc" checkout -q -- a/check.rows
printf 'row: tools   a row\n' >> "$cc/a/check.rows"
(cd "$cc" && python3 -I "$tool" --claim-changes HEAD > /dev/null 2>&1) &&
  bad "--claim-changes: a refused row block is accepted" || ok "--claim-changes: a refused row block is exit 1 too"
git -C "$cc" checkout -q -- a/check.rows
rm "$cc/a/check.rows"
got=$(cd "$cc" && python3 -I "$tool" --claim-changes HEAD 2> "$tmp/err")
[ "$got" = "a/b/three.txt	one	all
a/one.txt	two	all
a/two.txt	one	all" ] && ok "--claim-changes: a deleted file claims nothing" ||
  { bad "--claim-changes: a deleted file: $got"; cat "$tmp/err"; }
git -C "$cc" checkout -q -- a/check.rows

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
block_refused "a key a row does not have" 'row: tools   z\nrun: true\nwrites: z\n' "t/z/check.rows:3: 'writes: z' is not a key"
block_refused "a script row without reads" 'row: tools   z\nrun: true\n' "t/z/check.rows:1: a row of the tools kind without 'reads:'"
block_refused "reads with a word for a row" 'row: tools   z\nrun: true\nreads: a=t/z/x\n' \
  "t/z/check.rows:3: 'reads:' is one or more globs (\`<word>,...=<glob>\` only in a rows-from block)"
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
block_refused "gap-unless in a check.rows file" 'row: tools   z\nrun: true\ngap-unless: true\n' \
  "t/z/check.rows:3: 'gap-unless:' is a key of a script's header row"
block_refused "tests that is not a target's name" 'row: test    z\nrun: true\ntests: tests/z.rs\n' \
  "t/z/check.rows:3: 'tests:' is the names of root test targets"
block_refused "for-readers of a lane the row does not write" 'row: gen     z\nrun: true\nuses: r:lane\nfor-readers: lane\n' \
  "t/z/check.rows:4: 'for-readers:' is one lane the row writes"
block_refused "for-readers with a scope" 'row: gen     z\nrun: true\nuses: w:lane\nfor-readers: lane\nscope: one\n' \
  "t/z/check.rows:5: 'scope:' in a row made for the readers of a lane"
block_refused "two rows for the readers of one lane" \
  'row: gen     z\nrun: true\nuses: w:lane\nfor-readers: lane\n\nrow: gen     z2\nrun: true\nuses: w:lane\nfor-readers: lane\n' \
  "t/z/check.rows:9: a second row for the readers of lane lane"
block_refused "a weight that is not a count" 'row: tools   z\nrun: true\nweight: 0\n' "t/z/check.rows:3: a weight is a count of cores"
block_refused "paths in a row" 'row: tools   z\nrun: true\npaths: z\n' "t/z/check.rows:1: 'paths:' in a row"
block_refused "a row key in a claim" 'scope: one\nrun: true\n' "t/z/check.rows:2: 'run:' in a claim"
block_refused "a continued line first in a block" '  run: true\nrow: tools   z\n' 't/z/check.rows:1: a continued line with no line above it'

# The rows of the scripts' headers (--blocks): `# gate-row: ` and a line of
# a check.rows file, in the header of the script the row runs; read as the
# check.rows files are, the script in the path field, in the order of the
# paths; a row of a script kind has no scope but `local` (its reads reach it), the
# default scope of any other row is the claim of the script's path. The fixtures
# are written with `GR:` for the prefix (hdr_write), so that no line of
# this file starts with it: this file declares no row.
# hdr_write <file> <text>: <text> with each line's leading GR: made the prefix
hdr_write() {
  printf '%b' "$2" | sed 's/^GR:/# gate-row:/' > "$1"
}
hdr=$tmp/hdr
mkdir -p "$hdr/t/y" || exit 1
printf 'paths: y/*\nscope: two\n\nscope: one\n\nrow: tools   c row\nrun: true\nreads: t/check.rows\n' > "$hdr/t/check.rows"
hdr_write "$hdr/t/a.sh" '#!/bin/sh\n# SPDX-License-Identifier: Apache-2.0\n#\n# what the rows check\nGR: row: tools   a self-test\nGR: run: no_board_env bash t/a.sh\nGR:   --self-test\nGR: # a comment inside the block\nGR: uses: w:lane\nGR: reads: t/a.sh\n#\nGR: row: tools   a second row\nGR: run: t/a.sh --check\nGR: reads: t/a.sh\nGR: scope: local\n\n# the header goes on past a blank line\nset -u\n'
hdr_write "$hdr/t/y/b.py" '#!/usr/bin/env python3\nGR: row: gen     b == its table\nGR: run: python3 -I t/y/b.py --check\nGR: reads: t/y/b.py\n"""b"""\n'
hdr_write "$hdr/t/y/c.sh" '#!/bin/sh\nGR:row: tools   no blank after the prefix, still a line\nGR:run: t/y/c.sh\nGR:reads: t/y/c.sh\n#\n#   # gate-row: row: tools   not at the start of the line, no row\n'
hdr_write "$hdr/t/y/d.sh" '#!/bin/sh\nGR: row: gen     d, a gap unless its probe passes, not in --quick\nGR: run: t/y/d.sh\nGR: reads: t/y/d.sh\nGR: gap-unless: t/y/d.sh --probe\nGR: quick: no\n'
git -C "$hdr" init -q && git -C "$hdr" add t || exit 1
want="row${us}t/a.sh${us}tools   a self-test${us}${us}w:lane${us}${us}${us}${us}${us}${us}${us}${us}${us}t/a.sh${us}no_board_env${us}bash${us}t/a.sh${us}--self-test
row${us}t/a.sh${us}tools   a second row${us}local${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}t/a.sh${us}t/a.sh${us}--check
row${us}t/check.rows${us}tools   c row${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}t/check.rows${us}true
row${us}t/y/b.py${us}gen     b == its table${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}t/y/b.py${us}python3${us}-I${us}t/y/b.py${us}--check
row${us}t/y/c.sh${us}tools   no blank after the prefix, still a line${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}t/y/c.sh${us}t/y/c.sh
row${us}t/y/d.sh${us}gen     d, a gap unless its probe passes, not in --quick${us}${us}${us}${us}${us}${us}t/y/d.sh --probe${us}no${us}${us}${us}${us}t/y/d.sh${us}t/y/d.sh"
got=$(cd "$hdr" && python3 -I "$tool" --blocks 2> "$tmp/err")
if [ "$got" = "$want" ]; then
  ok "--blocks: the rows of the scripts' headers, read as check.rows blocks, no scope on a row of a script kind but local"
else
  bad "--blocks on the stand-in headers"
  diff <(echo "$want") <(echo "$got") | tr "$us" '|'
  cat "$tmp/err"
fi
got=$(cd "$hdr" && python3 -I "$tool" --claims 2> "$tmp/err")
[ "$got" = "t	y/*	two
t	*	one" ] && ok "--claims: a header's rows claim nothing" || { bad "--claims with header rows: $got"; cat "$tmp/err"; }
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
header_refused "a header: a key a row does not have" 'GR: row: tools   r\nGR: run: t/r.sh\nGR: writes: z\n' \
  "t/r.sh:3: 'writes: z' is not a key"
header_refused "a header: a row without run" '#!/bin/sh\nGR: row: tools   r\n' 't/r.sh:2: a row without'
header_refused "a header: a label declared in a check.rows file too" 'GR: row: tools   c row\nGR: run: t/r.sh\n' \
  "the row 'tools   c row' is declared a second time"
header_refused "a header: a claim" '#!/bin/sh\nGR: paths: x\nGR: scope: one\n' \
  "t/r.sh:2: a script's header declares rows"
header_refused "a header: a command that does not run the script" 'GR: row: tools   r\nGR: run: t/a.sh\n' \
  't/r.sh:2: the command does not run t/r.sh'
header_refused "a header: a row of a script kind without reads (nothing is assumed, not even its script)" \
  'GR: row: tools   r\nGR: run: t/r.sh\n' "t/r.sh:1: a row of the tools kind without 'reads:'"
header_refused "a header: a scope on a row of a script kind" 'GR: row: tools   r\nGR: run: t/r.sh\nGR: scope: one\n' \
  "t/r.sh:3: a row of the tools kind has no scope but local: a change reaches it by its 'reads:'"
header_refused "a header: a scope its script's change would not reach" 'GR: row: check   r\nGR: run: t/r.sh\nGR: scope: two\n' \
  't/r.sh:3: a change of t/r.sh (scopes: one) would not reach the row'
# a row of the scope `all` is reached by every change, its script's too
hdr_all=$tmp/hdrall
rm -rf "$hdr_all" && mkdir -p "$hdr_all" && cp -a "$hdr/t" "$hdr_all/" || exit 1
hdr_write "$hdr_all/t/r.sh" 'GR: row: check   r\nGR: run: t/r.sh\nGR: scope: all\n'
git -C "$hdr_all" init -q && git -C "$hdr_all" add t || exit 1
got=$(cd "$hdr_all" && python3 -I "$tool" --blocks 2> "$tmp/err")
grep -qF "row${us}t/r.sh${us}check   r${us}all${us}" <<<"$got" &&
  ok "a header: the scope all on a script whose path has another scope" ||
  { bad "a header: a row of the scope all is refused on a script of another scope"; cat "$tmp/err"; }
header_refused "a header: quick other than no" 'GR: row: tools   r\nGR: run: t/r.sh\nGR: quick: yes\n' \
  "t/r.sh:3: 'quick:' is 'no'"
header_refused "a header: a gap-unless word with a blank" "GR: row: tools   r\nGR: run: t/r.sh\nGR: gap-unless: t/r.sh 'a b'\n" \
  't/r.sh:3: a gap-unless command is words without blanks or quotes'
header_refused "a header: a gap-unless program that is not tracked" 'GR: row: tools   r\nGR: run: t/r.sh\nGR: gap-unless: t/missing.sh\n' \
  "t/r.sh:3: 't/missing.sh' is not a tracked file"
header_refused "a header: a line below the header" '#!/bin/sh\nset -u\nGR: row: tools   r\nGR: run: t/r.sh\n' \
  "t/r.sh:3: a '# gate-row:' line below the file's header declares no row"
header_refused "a header: rows-from without {} in its label" \
  'GR: row: tools   r\nGR: run: t/r.sh {}\nGR: rows-from: t/r.sh --list\nGR: reads: t/r.sh\n' "t/r.sh:1: a rows-from row has '{}' in its label"
header_refused "a header: rows-from without {} in its command" \
  'GR: row: tools   r {}\nGR: run: t/r.sh\nGR: rows-from: t/r.sh --list\nGR: reads: t/r.sh\n' "t/r.sh:1: a rows-from row has '{}' in its label and in its command"
header_refused "a header: a rows-from command that does not run the script" \
  'GR: row: tools   r {}\nGR: run: t/r.sh {}\nGR: rows-from: t/a.sh --list\nGR: reads: t/r.sh\n' 't/r.sh:3: the rows-from command does not run t/r.sh'
header_refused "a header: a rows-from word with a blank" \
  "GR: row: tools   r {}\nGR: run: t/r.sh {}\nGR: rows-from: t/r.sh 'a b'\nGR: reads: t/r.sh\n" 't/r.sh:3: a rows-from command is words without blanks or quotes'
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
hdr_write "$rf/t/g.sh" 'GR: row: tools   g check {}\nGR: run: no_board_env sh t/g.sh --check {}\nGR: rows-from: sh t/g.sh --list\nGR: uses: w:lane\nGR: reads: t/g.sh\n'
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
rf_row() { printf 'row%st/g.sh%s%s%s%sw:lane%s%s%s%s%s%s%s%s%s%s%s' "$us" "$us" "$1" "$us" "$us" "$us" "$us" "$us" "$us" "$us" "$us" "$us" "$us" "$us" "t/g.sh$us" "$2"; }
want="row${us}t/check.rows${us}tools   c row${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}t/check.rows${us}true
$(rf_row 'tools   g check a' "no_board_env${us}sh${us}t/g.sh${us}--check${us}a")
$(rf_row 'tools   g check b' "no_board_env${us}sh${us}t/g.sh${us}--check${us}b")
$(rf_row 'tools   g check c' "no_board_env${us}sh${us}t/g.sh${us}--check${us}c")"
got=$(cd "$rf" && python3 -I "$tool" --blocks 2> "$tmp/err")
[ "$got" = "$want" ] && ok "rows-from: a row for each word the command prints, with the block's keys" ||
  { bad "rows-from: the rows of the words"; diff <(echo "$want") <(echo "$got") | tr "$us" '|'; cat "$tmp/err"; }
touch "$rf/t/fail"
want="row${us}t/check.rows${us}tools   c row${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}${us}t/check.rows${us}true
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
# a rows-from block's reads: a glob written <word>,...=<glob> is the reads
# of those words' rows alone; a word the command does not print is refused
cp "$rf/t/g.sh" "$tmp/g.sh" || exit 1
sed -i 's|^# gate-row: reads: t/g.sh$|# gate-row: reads: t/common/** a=t/only-a a,c=t/a-c|' "$rf/t/g.sh"
got=$(cd "$rf" && python3 -I "$tool" --blocks 2> "$tmp/err" | cut -d"$us" -f3,14)
[ "$got" = "tools   c row${us}t/check.rows
tools   g check a${us}t/common/** t/only-a t/a-c t/g.sh
tools   g check b${us}t/common/** t/g.sh
tools   g check c${us}t/common/** t/a-c t/g.sh" ] && ok "rows-from: a <word>,...= glob is the reads of those rows alone" ||
  { bad "rows-from: the reads of the rows: $(tr "$us" '|' <<<"$got")"; cat "$tmp/err"; }
sed -i 's|a,c=t/a-c|a,z=t/a-z|' "$rf/t/g.sh"
if (cd "$rf" && python3 -I "$tool" --blocks > "$tmp/out" 2> "$tmp/err"); then
  bad "rows-from: reads of a row the command does not make is accepted"
elif grep -qF "t/g.sh:5: 'reads:' names rows the rows-from command does not make: z" "$tmp/err"; then
  ok "rows-from: reads of a row the command does not make is refused"
else
  bad "rows-from: reads of an unknown row, refused without its reason"; cat "$tmp/err"
fi
cp "$tmp/g.sh" "$rf/t/g.sh" || exit 1
rm -f "$rf/t/ran"
got=$(cd "$rf" && python3 -I "$tool" --claims 2> "$tmp/err")
[ "$got" = "t	y/*	two
t	*	one" ] && [ ! -e "$rf/t/ran" ] && ok "--claims: a rows-from command is not run" ||
  { bad "--claims with a rows-from block: $got"; cat "$tmp/err"; }
# a script whose path no claim reaches is `all`: every scope reaches its
# rows that are not of a script kind
rm -rf "$tmp/hdrall" && mkdir -p "$tmp/hdrall/t" || exit 1
hdr_write "$tmp/hdrall/t/u.sh" 'GR: row: check   u self-test\nGR: run: t/u.sh\n\nGR: row: check   u second row\nGR: run: t/u.sh --check\nGR: scope: one two\n'
git -C "$tmp/hdrall" init -q && git -C "$tmp/hdrall" add t || exit 1
got=$(cd "$tmp/hdrall" && python3 -I "$tool" --blocks 2> "$tmp/err" | cut -d"$us" -f3,4)
[ "$got" = "check   u self-test${us}all
check   u second row${us}one two" ] && ok "a header: a script no claim reaches has every scope; a scope of its own is accepted" ||
  { bad "a header in an unclaimed script: $got"; cat "$tmp/err"; }

# This tree. The plans are made as tools/check_scope_selftest.sh makes them:
# no dependency layout and no narrowed configuration, so the rows are the
# script's own.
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
  # A change of the first declaring file plans that file's rows, and skips
  # the declared rows of a file of another GPU (when one is declared).
  first=$(head -1 <<<"$rows" | cut -f3)
  first_gpu=$(head -1 <<<"$rows" | cut -f2 | tr , '\n' | grep '^gpu-')
  other=$(printf '%s\n' "$rows" | awk -F'\t' -v g="$first_gpu" '$2 !~ ("(^|,)" g "(,|$)") { print; exit }')
  changed=$(YAKOGL_CHECK_PATHS=tests/$first.rs YAKOGL_CHECK_PLAN=1 tools/check.sh --changed HEAD 2>&1 |
    sed 's/\x1b\[[0-9;]*m//g')
  missing=$(printf '%s\n' "$rows" | awk -F'\t' -v t="$first" '$3 == t' | while IFS=$'\t' read -r _ f t form _; do
    grep -qxF "$(plan_line "$f" "$t" "$form")" <<<"$changed" || echo "  $(plan_line "$f" "$t" "$form")"
  done)
  [ -z "$missing" ] && ok "a change of tests/$first.rs plans its rows" ||
    { bad "a change of tests/$first.rs does not plan:"; printf '%s\n' "$missing"; }
  if [ -n "$other" ]; then
    of=$(printf '%s' "$other" | cut -f2)
    ot=$(printf '%s' "$other" | cut -f3)
    oform=$(printf '%s' "$other" | cut -f4)
    want_skip=$(plan_line "$of" "$ot" "$oform")
    want_skip="skip  ${want_skip#plan  }"
    grep -qxF "$want_skip" <<<"$changed" && ok "it skips tests/$ot.rs's row of another GPU" ||
      bad "a change of tests/$first.rs does not skip: $want_skip"
  fi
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
