# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# selftest_checks.sh - a self-test's checks must all run, with no count kept
# by hand (issue #25329, the form of issue #25328 section 7). SOURCE it, do
# not run it.
#
# A check is known by its call site: the line of the script that calls it.
# The script's own check function calls checks_ran first; checks_ran records
# the line each check was called from. At the end checks_end reads the
# script's source, finds every line that calls a check, and compares the two
# sets:
#
#   - a check line that did not run fails the test, named by its line
#     (a check skipped by an early exit, a broken loop, a subshell);
#   - a check that ran from a line the source scan does not see fails too
#     (a call through eval or a variable: the scan must see every check);
#   - a run in which no check ran fails.
#
# A check in a loop or in a helper function called many times is one call
# site: it must run at least once. So adding a check adds lines only at that
# check, and two changes that add different checks touch different lines.
# A check that may rightly not run (one branch of a condition) is called as
# <name>_if, defined here for each name: it is a check like the others, but
# its line is not required to run.
#
# Use:
#   . "$(dirname "$0")/selftest_checks.sh"      # the path to tools/
#   checks_sites check same                      # names that are checks
#   check() { checks_ran; ...the script's own check... }
#   same() { checks_ran; ...; }
#   ...
#   checks_end || exit 1
#
# checks_sites takes the names of the script's check functions (default:
# check). A name that calls another name (same calling check) makes both
# lines sites: the call of same and the line in same that calls check.
#
# The scan reads lines, not the shell's grammar: a call is a name at the
# start of a command (the line's start, or after ; & | ( { ! then do else
# if while until), with no open quote before it; comment lines and here-
# document bodies are skipped. tools/selftest_checks_selftest.sh checks it.

_checks_file=
_checks_helper=${BASH_SOURCE[0]}
_checks_names=" check "
declare -A _checks_ran=()
_checks_foreign=

# checks_sites NAME...: the functions whose calls are checks. Also defines
# NAME_if for each. Without a call the names are "check" (set at the end).
checks_sites() {
  local n
  _checks_names=" $* "
  for n in "$@"; do
    case $n in *[!A-Za-z0-9_]* | [0-9]* | "") echo "selftest_checks: '$n' is not a function name" >&2; return 2 ;; esac
    eval "${n}_if() { $n \"\$@\"; }"
  done
}

# checks_ran: call it first in each check function. Records the script's
# line of every check call on the stack (the call of same, and the call of
# check inside same).
checks_ran() {
  local i name src
  [ -n "$_checks_file" ] || _checks_file=${BASH_SOURCE[${#BASH_SOURCE[@]} - 1]}
  for ((i = 1; i < ${#FUNCNAME[@]} - 1; i++)); do
    name=${FUNCNAME[i]}
    [[ $_checks_names == *" ${name%_if} "* ]] || continue
    src=${BASH_SOURCE[i + 1]}
    [ "$src" = "$_checks_helper" ] && continue    # check called by check_if
    if [ "$src" = "$_checks_file" ]; then
      _checks_ran[${BASH_LINENO[i]}]=1
    else
      _checks_foreign+=" $src:${BASH_LINENO[i]}"
    fi
  done
  return 0    # the check functions of a script under set -e call this
}

# checks_scan [FILE]: "LINE req" for each line that calls a check, "LINE opt"
# for each line that calls <name>_if.
checks_scan() {
  local file=${1:-${_checks_file:-${BASH_SOURCE[${#BASH_SOURCE[@]} - 1]}}}
  awk -v names="$_checks_names" '
    # 1 when s leaves a quote open (so a name after it is inside a string)
    function quotes_open(s,   i, c, sq, dq) {
      sq = 0; dq = 0
      for (i = 1; i <= length(s); i++) {
        c = substr(s, i, 1)
        if (c == "\\" && !sq) { i++; continue }
        if (c == "\047" && !dq) sq = !sq
        else if (c == "\"" && !sq) dq = !dq
      }
      return sq || dq
    }
    BEGIN {
      n = split(names, w, " "); alt = ""
      for (i = 1; i <= n; i++) if (w[i] != "") alt = alt (alt == "" ? "" : "|") w[i]
      lead = "(^[[:space:]]*|[;&|({][[:space:]]*|(^|[[:space:]])(then|do|else|if|while|until|!)[[:space:]]+)"
      re = lead "(" alt ")(_if)?([[:space:]]|$)"
    }
    doc != "" {                       # inside a here-document body
      t = $0; if (strip) sub(/^\t+/, "", t)
      if (t == doc) doc = ""
      next
    }
    /^[[:space:]]*#/ { next }
    {
      s = $0; off = 0; kind = ""
      while (match(s, re)) {
        if (!quotes_open(substr($0, 1, off + RSTART))) {
          kind = (substr(s, RSTART, RLENGTH) ~ /_if([[:space:]]|$)/) ? "opt" : "req"
          break
        }
        off += RSTART + RLENGTH - 1; s = substr(s, RSTART + RLENGTH)
      }
      if (kind != "") print NR, kind
      # a here-document (<<WORD, <<-WORD, quoted or not; not <<<) starts on the next line
      t = $0
      while (match(t, /<<-?[[:space:]]*["\047]?[A-Za-z_][A-Za-z0-9_]*["\047]?/)) {
        if (substr(t, RSTART + 2, 1) == "<" || (RSTART > 1 && substr(t, RSTART - 1, 1) == "<")) { t = substr(t, RSTART + RLENGTH); continue }
        d = substr(t, RSTART + 2, RLENGTH - 2)
        strip = (substr(d, 1, 1) == "-"); if (strip) d = substr(d, 2)
        gsub(/[[:space:]"\047]/, "", d); doc = d
        break
      }
    }
  ' "$file"
}

# checks_end: 0 when every required check line ran and every check that ran
# is on a line the scan sees; else names each problem on stderr and returns 1.
checks_end() {
  local line kind bad=0 site
  local -A seen=()
  [ -n "$_checks_file" ] || _checks_file=${BASH_SOURCE[${#BASH_SOURCE[@]} - 1]}
  while read -r line kind; do
    seen[$line]=$kind
    if [ "$kind" = req ] && [ -z "${_checks_ran[$line]-}" ]; then
      echo "$_checks_file: the check at line $line did not run" >&2
      bad=1
    fi
  done < <(checks_scan "$_checks_file")
  for line in $(printf '%s\n' "${!_checks_ran[@]}" | sort -n); do
    [ -n "${seen[$line]-}" ] && continue
    echo "$_checks_file: a check ran from line $line, which the scan does not see as a check line" >&2
    bad=1
  done
  for site in $_checks_foreign; do
    echo "$_checks_file: a check ran from $site, outside the script" >&2
    bad=1
  done
  if [ ${#_checks_ran[@]} = 0 ]; then
    echo "$_checks_file: no check ran" >&2
    bad=1
  fi
  return $bad
}

# the default names, and check_if with them
checks_sites check
