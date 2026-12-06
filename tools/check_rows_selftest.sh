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

# This tree. The plans are made as tools/check_scope_selftest.sh makes them:
# no dependency layout and no narrowed configuration, so the rows are the
# script's own.
unset YAKOGL_CHECK_CONFIGS YAKOGL_CHECK_NO_CLIPPY CCFARM_DEPS_DIR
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
