#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/selftest_checks.py tools/selftest_checks.sh
#
#   tools/selftest_checks_selftest.sh
#
# Self-test of tools/selftest_checks.sh and tools/selftest_checks.py, the
# helpers that make a self-test's checks all run without a count kept by
# hand (issue #25329). Each case is a small script written to TMPDIR and
# run; its exit code and the lines it names are compared:
#
#   - every check ran (a loop, a wrapper, a call over several lines, a
#     here-document, a string and a comment that hold a check's name): 0;
#   - the same under set -e: 0 (a check function returns 0);
#   - a check skipped by a condition, an early return, an empty loop or a
#     subshell: 1, naming its line;
#   - two identical check lines, one skipped: the skipped one is named;
#   - a wrapper (same) whose own call is skipped while its inner check ran
#     from another call: the skipped call is named;
#   - a check called through eval or a variable: 1 (the scan cannot see it);
#   - a check called from a sourced file: 1;
#   - check_if that does not run: 0; no check at all: 1; check and
#     check_if without checks_sites: 0;
#   - the same for the Python helper (sites.ran, sites.end, optional); a
#     method of a check's name (ap.error) is not a check.
# Nothing here reads a board or the network.
set -u
here=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/selftest_checks.sh
. "$here/selftest_checks.sh"
checks_sites check
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

failed=0
check() { # check DESCRIPTION COMMAND...
  checks_ran
  local what=$1
  shift
  if "$@"; then
    echo "  ok    $what"
  else
    echo "  FAIL  $what"
    failed=$((failed + 1))
  fi
}

# bash case NAME: the lines after it on stdin are the body of a script that
# sources the helper with the names "check same"; its stderr goes to NAME.err
# and its exit code to NAME.rc.
case_sh() {
  {
    printf '. %q\n' "$here/selftest_checks.sh"
    echo 'checks_sites check same'
    echo 'check() { checks_ran; }'
    echo 'same() { checks_ran; check "$@"; }'
    echo 'same header'
    cat
    echo 'checks_end'
  } >"$tmp/$1.sh"
  bash "$tmp/$1.sh" >/dev/null 2>"$tmp/$1.err"
  echo $? >"$tmp/$1.rc"
}
rc() { [ "$(cat "$tmp/$1.rc")" = "$2" ]; }
names() { [ "$(grep -o 'line [0-9]*' "$tmp/$1.err" | tr '\n' ' ')" = "$2" ]; }
says() { grep -q -- "$2" "$tmp/$1.err"; }

# The header takes 5 lines (same is called once there, so the check line in
# its body has run), so a body line N is line N + 5.
case_sh all <<'EOF'
check one
for i in 1 2 3; do
  check "in a loop $i"
done
same "a wrapper"
check "over" \
  "several lines"
x=$(echo 1) && check after-and
if true; then check in-an-if; fi
cat >/dev/null <<'DOC'
check "inside a here-document"
DOC
echo "check a; check b" >/dev/null
# check "in a comment"
check_if "an optional check that runs"
if false; then check_if "an optional check that does not run"; fi
EOF
check "every check ran: exit 0, nothing named" eval 'rc all 0 && [ ! -s "$tmp/all.err" ]'

case_sh set_e <<'EOF'
set -e
check one
same two
check_if three
EOF
check "under set -e every check returns 0 and the script reaches its end: exit 0" \
  eval 'rc set_e 0 && [ ! -s "$tmp/set_e.err" ]'

case_sh cond <<'EOF'
check one
if false; then
  check "skipped by a condition"
fi
check three
EOF
check "a check skipped by a condition: exit 1, its line (8) named" eval 'rc cond 1 && names cond "line 8 "'

case_sh early <<'EOF'
f() {
  check "before the return"
  return
  check "after the return"
}
f
EOF
check "a check after an early return: its line (9) named" eval 'rc early 1 && names early "line 9 "'

case_sh empty_loop <<'EOF'
check one
for i in $(true); do
  check "in a loop of no items"
done
EOF
check "a loop of no items: the check in it (line 8) named" eval 'rc empty_loop 1 && names empty_loop "line 8 "'

case_sh subshell <<'EOF'
check one
( check "in a subshell" )
echo x | while read -r l; do check "in a pipeline"; done
EOF
check "checks in a subshell and in a pipeline (lost to the script): lines 7 and 8 named" \
  eval 'rc subshell 1 && names subshell "line 7 line 8 "'

case_sh twins <<'EOF'
check same-text
[ -n "" ] && check same-text
EOF
check "two identical check lines, the second skipped: line 7 named" eval 'rc twins 1 && names twins "line 7 "'

case_sh wrapper <<'EOF'
same first
false && same second
EOF
check "a wrapper call skipped (its inner check ran from the other call): line 7 named" \
  eval 'rc wrapper 1 && names wrapper "line 7 "'

case_sh eval <<'EOF'
check one
eval 'check "through eval"'
f=check
$f "through a variable"
EOF
check "checks through eval and a variable: exit 1, the scan does not see lines 7 and 9" \
  eval 'rc eval 1 && says eval "line 7, which the scan does not see" && says eval "line 9, which the scan does not see"'

echo 'check "in a sourced file"' >"$tmp/other.sh"
case_sh foreign <<EOF
check one
. "$tmp/other.sh"
EOF
check "a check from a sourced file: exit 1, named as outside the script" eval 'rc foreign 1 && says foreign "other.sh:1, outside the script"'

# not case_sh: its header runs a check
printf '. %q\ncheck() { checks_ran; }\ntrue\nchecks_end\n' "$here/selftest_checks.sh" >"$tmp/none.sh"
bash "$tmp/none.sh" >/dev/null 2>"$tmp/none.err"
echo $? >"$tmp/none.rc"
check "no check line and no check run: exit 1, 'no check ran'" eval 'rc none 1 && says none "no check ran"'

case_sh only_if <<'EOF'
false && check_if "never"
check one
EOF
check "check_if that never runs: exit 0" rc only_if 0

# not case_sh: no checks_sites, so the names are the default (check)
printf '. %q\ncheck() { checks_ran; echo "ran $1"; }\ncheck one\ncheck_if two\nchecks_end\n' "$here/selftest_checks.sh" >"$tmp/default.sh"
bash "$tmp/default.sh" >"$tmp/default.out" 2>"$tmp/default.err"
echo $? >"$tmp/default.rc"
check "without checks_sites, check is the name and check_if exists: exit 0, both ran" \
  eval 'rc default 0 && [ ! -s "$tmp/default.err" ] && [ "$(cat "$tmp/default.out")" = "ran one
ran two" ]'

# Python: the same cases through tools/selftest_checks.py.
case_py() {
  {
    echo 'import sys'
    printf 'sys.path.insert(0, %s)\n' "'$here'"
    echo 'from selftest_checks import Sites'
    echo 'sites = Sites("check", "same")'
    echo 'def check(*a): sites.ran()'
    echo 'def same(*a): sites.ran(); check(*a)'
    echo 'check_if = sites.optional(check)'
    echo 'same("header")'
    cat
    echo 'sys.exit(0 if sites.end() else 1)'
  } >"$tmp/$1.py"
  python3 -I "$tmp/$1.py" >/dev/null 2>"$tmp/$1.err"
  echo $? >"$tmp/$1.rc"
}
# The header takes 8 lines, so a body line N is line N + 8.
case_py py_all <<'EOF'
check("one")
for i in range(3):
    check("in a loop", i)
same("a wrapper")
check("over",
      "several lines")
s = "check('in a string')"
class O:
    def check(self, *a):
        pass
O().check("a method of the same name is not a check")
# check("in a comment")
if False:
    check_if("optional, not run")
check_if("optional, run")
EOF
check "python: every check ran: exit 0, nothing named" eval 'rc py_all 0 && [ ! -s "$tmp/py_all.err" ]'

case_py py_cond <<'EOF'
check("one")
if False:
    check("skipped")
for i in []:
    check("in a loop of no items")
same("first")
if False:
    same("second")
EOF
check "python: a skipped check, an empty loop, a skipped wrapper call: lines 11, 13, 16 named" \
  eval 'rc py_cond 1 && names py_cond "line 11 line 13 line 16 "'

case_py py_var <<'EOF'
check("one")
f = check
f("through a variable")
EOF
check "python: a check through a variable: exit 1, the scan does not see line 11" \
  eval 'rc py_var 1 && says py_var "line 11, which the scan does not see"'

printf 'import sys\nsys.path.insert(0, %s)\nfrom selftest_checks import Sites\nsites = Sites("check")\nsys.exit(0 if sites.end() else 1)\n' "'$here'" >"$tmp/py_none.py"
python3 -I "$tmp/py_none.py" >/dev/null 2>"$tmp/py_none.err"
echo $? >"$tmp/py_none.rc"
check "python: no check: exit 1, 'no check ran'" eval 'rc py_none 1 && says py_none "no check ran"'

if checks_end && [ "$failed" = 0 ]; then
  echo "selftest_checks_selftest: ok"
  exit 0
fi
echo "selftest_checks_selftest: $failed failed" >&2
exit 1
