# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# --carry <file>: a run takes over from the run before it
# (.github/workflows/main-watch.yml; docs/ci.md, section 7). A part of
# tools/check.sh, loaded after the change's plan (change.sh).
#
# <file> holds the rows that passed in the earlier run, each with the
# commit it passed at (tools/check_carry.py; a pass before the reads
# record's commit is dropped there). Of the rows this run would run (the
# rows the change reaches, the rows the record does not answer for):
#
#   - a row whose pass at <X> holds is not run. It holds when the change
#     from <X> to the work tree reaches the row by the rule of `--changed
#     <X>` with the same reads record: not by its definition (a change of
#     this script or of a check.rows file since <X>, rows_changed_by_script,
#     and a program that reads tools/check.sh), not by what it read (the
#     record answers for it and tools/check_reads.py plan with base <X>
#     does not want it), and no path .gitignore ignores was added; or when
#     nothing changed since <X>. The log says `skip  <row> (passed at <X>
#     ...)`; the summary counts it as carried. Its pass, at <X>, is a pass
#     of this run;
#   - a row with a pass that does not hold runs after every other row of
#     the script's order (`later <row>` where it stands);
#   - a row with no pass (it failed, was a gap, was not started, or is new)
#     runs where it stands.
#
# So the rows an earlier run left (--until) start first, and over
# consecutive runs every row gets a verdict. A row another row pulls as the
# writer of a lane it reads runs where it is pulled (declare.sh,
# lane_writers), carried or not. A row whose needed file is missing is not
# carried: it is the gap it is.
#
# At the end (summary.sh) the file is written again: each row that ran and
# passed at this run's commit, each carried row at its <X>. A row that
# failed, was a gap or was not started is not in it, nor is a row the
# change did not reach (the reads record answers for it). Without --carry
# nothing here runs.
#
# YAKOGL_CHECK_CARRY_PATHS=<file> stands in for the change from each
# commit (the self-test): its lines `<commit> <path>`; a commit no line
# names has no change.
declare -A CARRY_AT=() CARRY_SR=() CARRY_LATER=() CARRY_KEPT=()
CARRY_STEPS=()
CARRY_REPLAY=0
carried_n=0
carry_setup() {
  local head rec=() line kw sha label paths every sr l n_hold n_later out dir=$TEST_RUN/carry saved_sr=$SCRIPT_ROWS
  local -A labels_at=() valid=() want=()
  local -a shas=()
  mkdir -p "$dir" || return 0
  head=$(git rev-parse HEAD) || return 0
  ! reads_stale || rec=("$READS_COMMIT")
  while IFS= read -r line; do
    case "$line" in
    "pass "*)
      read -r kw sha label <<<"$line"
      [ -n "${labels_at[$sha]+x}" ] || shas+=("$sha")
      labels_at[$sha]+="$label"$'\n'
      ;;
    "note "*) echo "check.sh: --carry $CARRY_FILE: ${line#note }" ;;
    esac
  done < <(python3 -I tools/check_carry.py read "$CARRY_FILE" "$head" ${rec[@]+"${rec[@]}"})
  for sha in ${shas[@]+"${shas[@]}"}; do
    if [ -n "${YAKOGL_CHECK_CARRY_PATHS-}" ]; then
      paths=$(awk -v c="$sha" '$1 == c { print $2 }' "$YAKOGL_CHECK_CARRY_PATHS")
    else
      paths=$(paths_since "$sha")
    fi
    every= sr=
    valid=() want=()
    if [ -n "$paths" ] && grep -qxE "$defs_re" <<<"$paths"; then
      # the rows whose definition changed since <X>; the main plan's list
      # (the same file name) is set aside meanwhile
      [ -z "$saved_sr" ] || mv "$saved_sr" "$dir/main-script-rows"
      out=$(CHANGED_BASE=$sha; rows_changed_by_script && mv "$SCRIPT_ROWS" "$dir/script-rows.$sha")
      [ -z "$saved_sr" ] || mv "$dir/main-script-rows" "$saved_sr"
      if [ -e "$dir/script-rows.$sha" ]; then
        sr=$dir/script-rows.$sha
      else
        every=$(grep -m1 'every row' <<<"$out" | sed 's/^ *every row: //')
        every="every row: ${every:-the definitions of its rows could not be compared}"
      fi
    fi
    if [ -n "$paths" ] && [ -z "$every" ]; then
      if [ -z "$READS_STALE" ]; then
        every="no reads record answers"
      else
        # shellcheck disable=SC2086  # the paths are words
        while IFS= read -r line; do
          case "$line" in
          "valid "*) valid[${line#valid }]=1 ;;
          "want "*) want[${line#want }]=1 ;;
          "every "*) every="every row: an added path .gitignore ignores" ;;
          esac
        done < <(python3 -I tools/check_reads.py plan "$READS_FILE" "$READS_STALE" "$sha" $paths)
      fi
    fi
    n_hold=0 n_later=0
    while IFS= read -r l; do
      [ -n "$l" ] || continue
      if [ -z "$paths" ] || { [ -z "$every" ] && [ -n "${valid[$l]+x}" ] && [ -z "${want[$l]+x}" ] &&
        ! { [ -n "$sr" ] && grep -qxF -- "$l" "$sr"; }; }; then
        CARRY_AT[$l]=$sha CARRY_SR[$l]=$sr
        n_hold=$((n_hold + 1))
      else
        CARRY_LATER[$l]=$sha
        n_later=$((n_later + 1))
      fi
    done <<<"${labels_at[$sha]}"
    echo "check.sh: --carry: $((n_hold + n_later)) row(s) passed at ${sha:0:10}; the change since, $(grep -c . <<<"$paths") path(s)${every:+ ($every)}, leaves $n_hold passed and reaches $n_later, which run after the rows with no pass"
  done
}
# carry_step <label> <uses> <key> <needs> <needs how> <weight> <command...>: 0
# when the row is carried or put off (it is not started here), 1 when it
# runs where it stands. step calls it for a row it would run, unless the
# row is pulled as a lane's writer or replayed by carry_replay.
carry_step() {
  local label=$1 uses=$2 key=$3 needs=$4 how=$5 w=$6 x u
  shift 6
  if [ -n "${CARRY_AT[$label]+x}" ]; then
    # a row whose needed file is missing is a gap, and a row whose program
    # reads tools/check.sh is reached by a change of it since <X>
    if { [ -n "$needs" ] && needs_missing "$needs" "$how"; } ||
      { [ -n "${CARRY_SR[$label]}" ] && SCRIPT_ROWS=${CARRY_SR[$label]} script_row_wanted "$label" "$@"; }; then
      CARRY_LATER[$label]=${CARRY_AT[$label]}
      unset "CARRY_AT[$label]"
    else
      x=${CARRY_AT[$label]}
      lane_skipped "$uses" "$ROW_SCOPES" "$label" "$key" "$needs" "$how" "$@"
      for u in $uses; do
        case "$u" in w:tree) ;; w:?*) LANE_SKIPPED_CARRY[${u#w:}]=1 ;; esac
      done
      CARRY_KEPT[$label]=$x
      carried_n=$((carried_n + 1))
      queue_line "$(printf '\033[2mskip  %s (passed at %s; the change since does not reach it)\033[0m' "$label" "${x:0:10}")"
      return 0
    fi
  fi
  [ -n "${CARRY_LATER[$label]+x}" ] || return 1
  lane_skipped "$uses" "$ROW_SCOPES" "$label" "$key" "$needs" "$how" "$@"
  for u in $uses; do
    case "$u" in w:tree) ;; w:?*) LANE_SKIPPED_CARRY[${u#w:}]=1 ;; esac
  done
  CARRY_STEPS+=("$(printf '%q ' "$uses" "$ROW_SCOPES" "$label" "$key" "$needs" "$how" "$w" "$@")")
  queue_line "$(printf '\033[2mlater %s (passed at %s; the change since reaches it: it runs after the rows with no pass)\033[0m' "$label" "${CARRY_LATER[$label]:0:10}")"
  return 0
}
# carry_taken <label>: the row is pulled as the writer of a lane a planned
# row reads (lane_writers): it runs there, so it is neither carried nor
# put off any more.
carry_taken() {
  if [ -n "${CARRY_KEPT[$1]+x}" ]; then
    unset "CARRY_KEPT[$1]"
    carried_n=$((carried_n - 1))
  fi
  unset "CARRY_LATER[$1]"
}
# carry_replay: the rows put off, in the script's order, after every other
# row (summary.sh, before the rows are drained).
carry_replay() {
  local saved
  local -a w
  CARRY_REPLAY=1
  for saved in ${CARRY_STEPS[@]+"${CARRY_STEPS[@]}"}; do
    eval "w=($saved)"
    [ -n "${CARRY_LATER[${w[2]}]+x}" ] || continue
    unset "CARRY_LATER[${w[2]}]"
    ROW_USES=${w[0]} ROW_SCOPES=${w[1]} ROW_KEY=${w[3]} ROW_NEEDS=${w[4]} ROW_NEEDS_HOW=${w[5]} ROW_WEIGHT=${w[6]}
    step "${w[2]}" "${w[@]:7}"
  done
  CARRY_STEPS=()
}
# carry_write: the passes of this run into the file (tools/check_carry.py
# write): the rows that ran and passed (or whose input key passed on main)
# at this commit, the carried ones at theirs.
carry_write() {
  local head n v l
  [ -z "${YAKOGL_CHECK_PLAN-}" ] || return 0
  head=$(git rev-parse HEAD) || return 0
  {
    for ((n = 1; n <= entries; n++)); do
      [ -e "$ROWS/$n.label" ] || continue
      v=$(cat "$ROWS/$n.verdict" 2>/dev/null)
      case "$v" in ok | cached\ *) printf '%s\t%s\n' "$head" "$(cat "$ROWS/$n.label")" ;; esac
    done
    for l in "${!CARRY_KEPT[@]}"; do printf '%s\t%s\n' "${CARRY_KEPT[$l]}" "$l"; done
  } | python3 -I tools/check_carry.py write "$CARRY_FILE" "$head" &&
    echo "check.sh: --carry: the passes of this run (each row at the commit it passed at) are in $CARRY_FILE" ||
    echo "check.sh: --carry: the passes of this run were NOT written to $CARRY_FILE"
}
[ -z "$CARRY_FILE" ] || carry_setup
# the record's list of rows whose definition changed since it (change.sh,
# reads_stale) is not read after this
[ -z "$READS_STALE" ] || rm -f "$READS_STALE"
