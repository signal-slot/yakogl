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
claim_refused "a key other than scope and paths" 'scope: one\nreads: z\n' "x/check.rows:2: 'reads: z' is not"
claim_refused "a block without scope" 'paths: y\n' 'x/check.rows:1: a block without'
claim_refused "a scope that is not a word" 'scope: One\n' 'x/check.rows:1: a scope is one or more lower-case words'
claim_refused "paths with no glob" 'paths:\nscope: one\n' "x/check.rows:1: 'paths:' names no glob"
claim_refused "a key twice in a block" 'scope: one\nscope: two\n' "x/check.rows:2: 'scope: two' is not"

# The rows of the check.rows files (--blocks): a block with `row:` is a row,
# in the order of the file, the files by path; without `scope:` the row has
# the scopes of its directory's claim; a line that starts with a blank
# continues the line above it; the fields are split by the unit separator.
blk=$tmp/blk
mkdir -p "$blk/t/x" "$blk/t/y" || exit 1
cat > "$blk/t/check.rows" <<'EOF2'
paths: y/*
scope: two

# a row of the tools directory, its own scope
row: tools   a tool's self-test
run: python3 -I t/tool.py --self-test
scope: tools local
EOF2
cat > "$blk/t/x/check.rows" <<'EOF2'
scope: one

row: run     x check (its result line)
run: t/x/check.sh 'two words'
  --flag
uses: w:lane r:other
rowkey: key_tree t/x
needs: build/x/in.bin tools/make-in.sh makes it
EOF2
cat > "$blk/t/y/check.rows" <<'EOF2'
# rows only: the scope is the claim above (two)
row: gen     y == its generator
run: no_board_env bash t/y/gen.sh --check
EOF2
: > "$blk/t/tool.py"
: > "$blk/t/x/check.sh"
: > "$blk/t/y/gen.sh"
git -C "$blk" init -q && git -C "$blk" add t || exit 1
us=$'\x1f'
want="row${us}t/check.rows${us}tools   a tool's self-test${us}tools local${us}${us}${us}${us}${us}${us}${us}${us}python3${us}-I${us}t/tool.py${us}--self-test
row${us}t/x/check.rows${us}run     x check (its result line)${us}one${us}w:lane r:other${us}key_tree t/x${us}build/x/in.bin${us}tools/make-in.sh makes it${us}${us}${us}${us}t/x/check.sh${us}two words${us}--flag
row${us}t/y/check.rows${us}gen     y == its generator${us}two${us}${us}${us}${us}${us}${us}${us}${us}no_board_env${us}bash${us}t/y/gen.sh${us}--check"
got=$(cd "$blk" && python3 -I "$tool" --blocks 2> "$tmp/err")
if [ "$got" = "$want" ]; then
  ok "--blocks: the rows by file and in the file's order, a continued line, the directory's claim as the default scope, the words as the shell splits them"
else
  bad "--blocks on the stand-in rows"
  diff <(echo "$want" | tr "$us" '|') <(echo "$got" | tr "$us" '|')
  cat "$tmp/err"
fi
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
if [ "$at" = "$want" ] && [ "$now" != "$want" ] && printf '%s\n' "$now" | grep -qF "x check, renamed (its result line)${us}three${us}"; then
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

# A row's needs of the host (--blocks fields 8 to 10): the needs as written,
# the gap text of the first one missing here (its ${NAME} values filled in),
# and `quick: no`. A need is met by any of its alternatives (`or`); the
# file form is not decided here (check.sh looks when the row runs).
hn=$tmp/hn
mkdir -p "$hn/t/d/sub" "$hn/t/corpus" && : > "$hn/t/corpus/a.test" && : > "$hn/t/notexec" &&
  printf '#!/bin/sh\n' > "$hn/t/tool" && chmod +x "$hn/t/tool" || exit 1
# host_case <what> <needs lines> <want gap text, or empty> [<env>...]
host_case() {
  local what=$1 needs=$2 want=$3 got
  shift 3
  printf 'row: tools   h\nrun: true\n%b' "$needs" > "$hn/t/check.rows"
  rm -rf "$hn/.git" && git -C "$hn" init -q && git -C "$hn" add t || exit 1
  if ! got=$(cd "$hn" && env "$@" python3 -I "$tool" --blocks 2> "$tmp/err"); then
    bad "host needs, $what: refused"; cat "$tmp/err"; return
  fi
  got=$(printf '%s\n' "$got" | cut -d"$us" -f10)
  if [ "$got" = "$want" ]; then ok "host needs, $what"; else bad "host needs, $what: gap '$got', want '$want'"; fi
}
host_case "a set variable" 'needs: env HN_SET the gap\n' "" HN_SET=1
host_case "an unset variable: its gap text" 'needs: env HN_SET no HN_SET here\n' "no HN_SET here" -u HN_SET
host_case "an empty variable is missing" 'needs: env HN_SET no HN_SET here\n' "no HN_SET here" HN_SET=
host_case "a directory, \${NAME} filled in" 'needs: dir ${HN_D}/sub no sub at ${HN_D}\n' "" HN_D="$hn/t/d"
host_case "a missing directory: its text with the value" 'needs: dir ${HN_D}/nosub no nosub at ${HN_D}\n' \
  "no nosub at $hn/t/d" HN_D="$hn/t/d"
host_case "\${NAME:-default}: the default when unset" 'needs: dir ${HN_D:-t/d}/sub no sub\n' "" -u HN_D
host_case "an executable file" 'needs: exec t/tool not executable\n' ""
host_case "a file that is not executable" 'needs: exec t/notexec not executable\n' "not executable"
host_case "a pattern that matches" 'needs: glob ${HN_C}/*.test no corpus at ${HN_C}\n' "" HN_C="$hn/t/corpus"
host_case "a pattern that matches nothing" 'needs: glob ${HN_C}/*.test no corpus at '"'"'${HN_C}'"'"'\n' "no corpus at ''" HN_C=
host_case "a program on PATH" 'needs: program sh no sh\n' ""
host_case "an alternative that is there" 'needs: program hn-no-such-program or exec t/tool neither\n' ""
host_case "no alternative there" 'needs: program hn-no-such-program or exec t/notexec neither\n' "neither"
host_case "a rustup target no toolchain has" 'needs: target hn-no-such-target no hn target\n' "no hn target"
host_case "the first missing need names the gap" \
  'needs: env HN_A no HN_A\nneeds: env HN_B no HN_B\n' "no HN_B" -u HN_B HN_A=1
host_case "a gap text keeps its spacing, continued on the next line" \
  'needs: env HN_A\n  clippy  a label: no HN_A\n' "clippy  a label: no HN_A" -u HN_A
printf 'row: tools   h\nrun: true\nneeds: env HN_A no HN_A\nneeds: build/h.bin make it\nquick: no\n' > "$hn/t/check.rows"
rm -rf "$hn/.git" && git -C "$hn" init -q && git -C "$hn" add t || exit 1
got=$(cd "$hn" && env -u HN_A python3 -I "$tool" --blocks 2> "$tmp/err")
[ "$got" = "row${us}t/check.rows${us}tools   h${us}all${us}${us}${us}build/h.bin${us}make it${us}env HN_A no HN_A${us}no HN_A${us}no${us}true" ] &&
  ok "host needs: the file need beside them, the needs as written, quick: no" ||
  { bad "host needs: the fields of a row with every kind of need: $(printf '%s' "$got" | tr "$us" '|')"; cat "$tmp/err"; }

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
block_refused "a label declared twice" "row: tools   a tool's self-test\nrun: true\n" "is declared a second time"
block_refused "a command the shell cannot split" "row: tools   z\nrun: echo 'open\n" 't/z/check.rows:2: the command does not split'
block_refused "a program path that is not tracked" 'row: tools   z\nrun: t/z/missing.sh\n' "t/z/check.rows:2: 't/z/missing.sh' is not a tracked file"
block_refused "a lane that is not w:NAME or r:NAME" 'row: tools   z\nrun: true\nuses: lane\n' 't/z/check.rows:3: a lane is w:NAME or r:NAME'
block_refused "a rowkey without its key function" 'row: tools   z\nrun: true\nrowkey: t/z\n' 't/z/check.rows:3: a rowkey starts with a key_* function'
block_refused "needs without how" 'row: tools   z\nrun: true\nneeds: build/z\n' "t/z/check.rows:3: 'needs:' is a file and how to make it"
block_refused "a second file need" 'row: tools   z\nrun: true\nneeds: build/a make a\nneeds: build/b make b\n' "t/z/check.rows:4: a second file 'needs:'"
block_refused "a host need without its gap text" 'row: tools   z\nrun: true\nneeds: env Z\n' "t/z/check.rows:3: 'needs:' is a file"
block_refused "a host need without its subject" 'row: tools   z\nrun: true\nneeds: dir\n' "t/z/check.rows:3: 'needs:' is a file"
block_refused "an env need that is no variable name" 'row: tools   z\nrun: true\nneeds: env Z-1 no Z\n' "t/z/check.rows:3: 'needs:' is a file"
block_refused "an alternative without its subject" 'row: tools   z\nrun: true\nneeds: env Z or dir\n' "t/z/check.rows:3: 'needs:' is a file"
block_refused "quick other than no" 'row: tools   z\nrun: true\nquick: yes\n' "t/z/check.rows:3: 'quick:' is 'no'"
block_refused "needs in a claim" 'scope: one\nneeds: env Z no Z\n' "t/z/check.rows:2: 'needs:' in a claim"
block_refused "paths in a row" 'row: tools   z\nrun: true\npaths: z\n' "t/z/check.rows:1: 'paths:' in a row"
block_refused "a row key in a claim" 'scope: one\nrun: true\n' "t/z/check.rows:2: 'run:' in a claim"
block_refused "a continued line first in a block" '  run: true\nrow: tools   z\n' 't/z/check.rows:1: a continued line with no line above it'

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
    printf '%s\n' "$full" | grep -qxF "$(plan_line "$f" "$t" "$form")" || echo "  $(plan_line "$f" "$t" "$form")"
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
  first=$(printf '%s\n' "$rows" | head -1 | cut -f3)
  first_gpu=$(printf '%s\n' "$rows" | head -1 | cut -f2 | tr , '\n' | grep '^gpu-')
  other=$(printf '%s\n' "$rows" | awk -F'\t' -v g="$first_gpu" '$2 !~ ("(^|,)" g "(,|$)") { print; exit }')
  changed=$(YAKOGL_CHECK_PATHS=tests/$first.rs YAKOGL_CHECK_PLAN=1 tools/check.sh --changed HEAD 2>&1 |
    sed 's/\x1b\[[0-9;]*m//g')
  missing=$(printf '%s\n' "$rows" | awk -F'\t' -v t="$first" '$3 == t' | while IFS=$'\t' read -r _ f t form _; do
    printf '%s\n' "$changed" | grep -qxF "$(plan_line "$f" "$t" "$form")" || echo "  $(plan_line "$f" "$t" "$form")"
  done)
  [ -z "$missing" ] && ok "a change of tests/$first.rs plans its rows" ||
    { bad "a change of tests/$first.rs does not plan:"; printf '%s\n' "$missing"; }
  if [ -n "$other" ]; then
    of=$(printf '%s' "$other" | cut -f2)
    ot=$(printf '%s' "$other" | cut -f3)
    oform=$(printf '%s' "$other" | cut -f4)
    want_skip=$(plan_line "$of" "$ot" "$oform")
    want_skip="skip  ${want_skip#plan  }"
    printf '%s\n' "$changed" | grep -qxF "$want_skip" && ok "it skips tests/$ot.rs's row of another GPU" ||
      bad "a change of tests/$first.rs does not skip: $want_skip"
  fi
fi

[ "$fails" -eq 0 ] || { echo "check_rows_selftest: $fails failed"; exit 1; }
echo "check_rows_selftest: all passed"
