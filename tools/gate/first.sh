# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# YAKOGL_CHECK_FIRST=<file>: the rows <file> names start before the others.
# A part of tools/check.sh. A pull request's run passes the rows that
# failed in its previous run (tools/ci/last_failed_rows.py, gate.yml), so
# that a failure that is still there ends the run early
# (--stop-at-failure).
#
# Only the order changes. Every row is selected, skipped, left out or
# answered as without the file, by the same rules; none is run less.
# <file> holds one row label a line. Its text comes from an earlier run's
# log and is not trusted: it is only compared, whole line by whole line, with
# the labels of this run's own rows, and a line that is none of them does
# nothing. No file, or an empty one: nothing here runs.
#
# How: `step` reaches the rows in the script's order. A named row starts
# where it is reached; any other is put off (first_step) and started by
# first_replay, in the script's order, once the last row has been reached
# (summary.sh). Nothing waits meanwhile: reaching the rows takes seconds, and
# the named rows run during it.
#
# The lanes (declare.sh). A named row that reads a lane pulls the lane's last
# writer before it, as it does when the change skipped that writer. A
# lane can have several writers, so the replay does not go on from the
# state this leaves: it starts from no state and goes through every writer
# again (FIRST_EVENTS), those that were skipped or have run included. So a
# put-off row pulls the writer that stands before it in the script, not
# the script's last one. A writer that has already run is not started
# again, unless another row has written the lane since and a later row
# reads it (LANE_HOLDS). This is exact while no row uses several lanes of
# which one has several writers and is read: running such a writer again
# would also write its other lane again. No row is like that, and the
# self-test (tools/ci/last_failed_rows_selftest.sh) checks the real rows' lanes.
#
# FIRST_PHASE: 0 off, 1 while the rows are reached, 2 in the replay.
FIRST_PHASE=0
FIRST_LABELS=
FIRST_N=0
FIRST_FOUND=0
# "<kind> <the saved step>" of each row reached: `later` (put off), `ran`
# (named, started where it stood), `skip` (a writer the change skipped).
FIRST_EVENTS=()
# FIRST_RAN[<index of the event>]: the row has started
# LANE_SKIPPED_FIRST[NAME]: "<index> <kind>" of the writer in LANE_SKIPPED
# LANE_HOLDS[NAME]: the row that wrote the lane last
declare -A FIRST_RAN=() LANE_SKIPPED_FIRST=() LANE_HOLDS=()
first_setup() {
  [ -s "$FIRST_FILE" ] || return 0
  if [ -n "$CARRY_FILE" ]; then
    echo "check.sh: YAKOGL_CHECK_FIRST is not used: --carry orders the rows"
    return 0
  fi
  FIRST_LABELS=$'\n'$(tr -d '\000\r' < "$FIRST_FILE")$'\n'
  FIRST_N=$(grep -c . <<<"$FIRST_LABELS")
  [ "$FIRST_N" -eq 0 ] || FIRST_PHASE=1
}
# first_event <kind> <uses> <key> <needs> <needs how> <weight> <label>
# <command...>: remember the row, and as the writer of its lanes when it
# does not start here.
first_event() {
  local kind=$1 uses=$2 key=$3 needs=$4 how=$5 w=$6 label=$7
  shift 7
  FIRST_EVENTS+=("$kind $(printf '%q ' "$uses" "$ROW_SCOPES" "$label" "$key" "$needs" "$how" "$w" "$@")")
  if [ "$kind" = ran ]; then
    FIRST_RAN[$((${#FIRST_EVENTS[@]} - 1))]=1
    return 0
  fi
  first_lanes "$((${#FIRST_EVENTS[@]} - 1))" "$kind" "$uses" "$ROW_SCOPES" "$label" "$key" "$needs" "$how" "$@"
}
# first_lanes <index> <kind> <lane_skipped's arguments>: the row is the
# writer a later reader of its lanes pulls.
first_lanes() {
  local mark="$1 $2" u
  shift 2
  lane_skipped "$@"
  for u in $1; do
    case "$u" in w:tree) ;; w:?*) LANE_SKIPPED_FIRST[${u#w:}]=$mark ;; esac
  done
}
# first_step <first_event's arguments but the kind>: 0 when the row is put
# off, 1 when it starts where it stands. step calls it for a row it would
# start that no reader pulled.
first_step() {
  local label=$6
  if [[ "$FIRST_LABELS" == *$'\n'"$label"$'\n'* ]] && { [ -z "$ONLY" ] || [[ "$label" =~ $ONLY ]]; }; then
    FIRST_FOUND=$((FIRST_FOUND + 1))
    first_event ran "$@"
    return 1
  fi
  first_event later "$@"
}
# first_pulled <lane>: a reader pulls the lane's writer (lane_writers): it
# starts now. One the change skipped is no longer counted as skipped.
first_pulled() {
  local i kind
  read -r i kind <<<"${LANE_SKIPPED_FIRST[$1]}"
  FIRST_RAN[$i]=1
  [ "$kind" != skip ] || skips=$((skips - 1))
}
# first_replay: the rows put off, in the script's order (the header).
first_replay() {
  local i kind u held
  local -a w
  FIRST_PHASE=2
  queue_line "check.sh: started first: $FIRST_FOUND row(s) that failed in the previous run, of $FIRST_N named (one that is no row of this run is ignored); now the others, in the script's order"
  LANE_SKIPPED=() LANE_SEEN=() LANE_SKIPPED_ONLY=() LANE_SKIPPED_CARRY=() LANE_SKIPPED_FIRST=()
  for ((i = 0; i < ${#FIRST_EVENTS[@]}; i++)); do
    kind=${FIRST_EVENTS[$i]%% *}
    eval "w=(${FIRST_EVENTS[$i]#* })"
    if [ -n "${FIRST_RAN[$i]+x}" ]; then
      held=1
      for u in ${w[0]}; do
        case "$u" in w:tree) ;; w:?*) [ "${LANE_HOLDS[${u#w:}]-}" = "${w[2]}" ] || held=0 ;; esac
      done
      if [ "$held" -eq 1 ]; then
        lane_written "${w[0]}" "${w[2]}"
      else
        first_lanes "$i" later "${w[@]:0:6}" "${w[@]:7}"
      fi
    elif [ "$kind" = skip ]; then
      first_lanes "$i" skip "${w[@]:0:6}" "${w[@]:7}"
    else
      FIRST_RAN[$i]=1
      ROW_USES=${w[0]} ROW_SCOPES=${w[1]} ROW_KEY=${w[3]} ROW_NEEDS=${w[4]} ROW_NEEDS_HOW=${w[5]} ROW_WEIGHT=${w[6]}
      step "${w[2]}" "${w[@]:7}"
    fi
  done
  FIRST_EVENTS=()
}
[ -z "$FIRST_FILE" ] || first_setup
