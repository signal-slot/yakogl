# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# What a row declares before its step: the lanes it reads and writes, its
# input key, the paths it needs, its weight, and the order the lanes give
# the rows of the pool. A part of tools/check.sh.

ROW_USES=
# FOR_READERS[NAME]: the declared row that makes lane NAME for its readers
# (`for-readers: NAME` in its block, tools/check_rows.py), as the fields of
# its block, until it is planned. Such a row is not planned where its block
# stands: the first `uses` line of the plan's order that reads the lane
# plans it just before its own row, with that row's marks; when the plan
# skips it there, the first planned reader plans it (lane_writers). So what
# it makes is made exactly when a row of the run reads it, and not at all
# when none does.
declare -A FOR_READERS=()
uses() {
  local u
  for u in $*; do
    case "$u" in r:?*) [ -z "${FOR_READERS[${u#r:}]+x}" ] || for_readers_row "${u#r:}" ;; esac
  done
  ROW_USES="$*"
}
# for_readers_row <lane>: plan the row that makes the lane, here, with the
# marks of the row being declared, whose own lines stay as they are.
for_readers_row() {
  local key=$ROW_KEY needs=$ROW_NEEDS how=$ROW_NEEDS_HOW w=$ROW_WEIGHT tests=$ROW_TESTS
  local -a b
  eval "b=(${FOR_READERS[$1]})"
  unset "FOR_READERS[$1]"
  ROW_KEY= ROW_NEEDS= ROW_NEEDS_HOW= ROW_WEIGHT= ROW_TESTS=
  ROW_USES=${b[4]}
  [ -z "${b[5]}" ] || rowkey "${b[5]}"
  [ -z "${b[6]}" ] || needs "${b[6]}" "${b[7]}"
  [ -z "${b[10]}" ] || weight "${b[10]}"
  [ -z "${b[11]}" ] || tests_row ${b[11]}
  step "${b[2]}" "${b[@]:13}"
  ROW_KEY=$key ROW_NEEDS=$needs ROW_NEEDS_HOW=$how ROW_WEIGHT=$w ROW_TESTS=$tests
}
# rowkey <function> [args]: the row after it has an input key (below).
ROW_KEY=
rowkey() { ROW_KEY="$*"; }
# needs <file> <how to make it>: the row after it reads <file>, which the
# checkout does not carry (gitignored). Without it the row is a gap naming
# the file, not a failed build. A plan and the key listing still list the row.
# <file> is one file, several separated by commas (each needed) or by `|`
# (one of them is enough; the gap names the first). Several needs of one
# row, each with its own text, are separated by the record separator in
# both arguments (a block's `needs:` lines); the first one missing is the
# gap.
ROW_NEEDS=
ROW_NEEDS_HOW=
needs() { ROW_NEEDS=$1; ROW_NEEDS_HOW=$2; }
# needs_missing <needs> <hows>: 0 when a needed file is missing, with
# "<file> is missing (<how>)" for the first such in NEEDS_MISSING; 1 when
# all are there.
needs_missing() {
  local nf alt found ni
  local -a need_files need_hows
  row_paths "$1"
  IFS=$'\x1e' read -r -a need_files <<<"$ROW_PATHS_OUT"
  row_paths "$2"
  IFS=$'\x1e' read -r -a need_hows <<<"$ROW_PATHS_OUT"
  for ((ni = 0; ni < ${#need_files[@]}; ni++)); do
    while IFS= read -r nf; do
      found=0
      while IFS= read -r alt; do
        [ ! -f "$alt" ] || found=1
      done <<<"${nf//|/$'\n'}"
      [ "$found" -eq 0 ] || continue
      NEEDS_MISSING="${nf%%|*} is missing (${need_hows[$ni]-})"
      return 0
    done <<<"${need_files[$ni]//,/$'\n'}"
  done
  return 1
}
# ROW_PATHS[NAME]: `$NAME` in a declared row's `needs:` lines and command
# words is this path (row_paths): a place the gate finds when it starts,
# which a check.rows file cannot write. Filled at the rows line. A row that
# names a path not filled there is refused as the rows are read
# (tools/check_rows.py, unknown_paths), so no name reaches a row unreplaced.
declare -A ROW_PATHS=()
# row_paths <text>: the text with each `$NAME` of ROW_PATHS replaced, in
# ROW_PATHS_OUT.
row_paths() {
  local name
  ROW_PATHS_OUT=$1
  case "$1" in *\$*) ;; *) return 0 ;; esac
  for name in "${!ROW_PATHS[@]}"; do
    ROW_PATHS_OUT=${ROW_PATHS_OUT//\$$name/${ROW_PATHS[$name]}}
  done
}
# weight <N>: the row after it keeps N cores busy (the pool, above).
ROW_WEIGHT=
weight() {
  [[ ${1-} =~ ^[1-9][0-9]*$ ]] || { echo "check.sh: a weight line says '${1-}', not a count of cores" >&2; exit 2; }
  ROW_WEIGHT=$1
}
# row_weight <weight line or empty> <command...>: the row's weight in the
# pool, at most POOL_CORES (the pool, above).
row_weight() {
  local w=$1 a
  shift
  if [ -z "$w" ]; then
    w=1
    # the runner: past `env NAME=value...` and no_board_env
    if [ "${1-}" = env ]; then
      shift
      while [[ ${1-} == [A-Za-z_]*=* ]]; do shift; done
    fi
    [ "${1-}" != no_board_env ] || shift
    case "${1-}" in
    cargo_test)
      w=$((POOL_CORES / 4))
      for a in "${@:2}"; do
        case "$a" in
        --test | --test=* | --lib | --bin | --bin=* | --bins | --example | --example=* | --examples | \
          --bench | --bench=* | --benches | --doc | -p | --package | --package=*) w=1 ;;
        esac
      done
      ;;
    zephyr_*) w=2 ;;
    esac
  fi
  [ "$w" -ge 1 ] || w=1
  [ "$w" -le "$POOL_CORES" ] || w=$POOL_CORES
  echo "$w"
}
# pool_weight: the weights of the rows running now (the jobs of this shell
# are its rows; the stall watcher is disowned).
pool_weight() {
  local p sum=0
  for p in $(jobs -rp); do sum=$((sum + ${POOL_W[$p]-1})); done
  echo "$sum"
}
declare -A LANE_W=() LANE_R=()
# lane_tag <name> <done-file>...: adds each file to ROW_DEPS as <name>=<file>,
# so run_row can say which lane a row waited on (lockwait_summary).
lane_tag() {
  local name=$1 f
  shift
  for f; do ROW_DEPS="$ROW_DEPS $name=$f"; done
}
# lane_deps <n> <uses>: the done-files row <n> waits for, in ROW_DEPS, and
# the lanes updated for the rows after it.
lane_deps() {
  local n=$1 list=$2 u name me="$ROWS/$1.done"
  ROW_DEPS=
  case " $list " in *" w:tree "*) ;; *) list="$list r:tree" ;; esac
  for u in $list; do
    name=${u#?:}
    case "$u" in
    w:?*)
      lane_tag "$name" ${LANE_W[$name]-} ${LANE_R[$name]-}
      LANE_W[$name]=$me
      LANE_R[$name]=
      ;;
    r:?*)
      lane_tag "$name" ${LANE_W[$name]-}
      LANE_R[$name]="${LANE_R[$name]-} $me"
      ;;
    *) echo "check.sh: a uses line names '$u', not w:NAME or r:NAME" >&2; exit 2 ;;
    esac
  done
}
# A row that reads a lane (r:NAME) reads what the lane's writer (w:NAME)
# made, and a fresh checkout has none of it. So a planned reader plans the
# lane's last writer before it when the plan skipped that writer, however
# either was chosen (a changed row definition, a program that reads
# check.sh, the reads record, --local), and the writer's own reads the same
# way. Lanes only ordered rows before: PR #25403's gate ran the api coverage
# row (its tool names check.sh) without the yakogl-capi build that makes the
# archive it reads (issue #25422). `tree`, every row's implicit r:tree, is
# the checkout itself: no row makes it, so it plans nothing.
# LANE_SKIPPED[NAME]: the last writer the plan skipped, as its saved `step`;
# LANE_SEEN[NAME]: a writer was reached, planned or skipped; LANE_PULL=1:
# the next `step` is such a writer, planned without asking wanted().
# LANE_SKIPPED_ONLY[NAME]: that writer was left out by --only (counted in
# only_left_n, not in skips). LANE_SKIPPED_CARRY[NAME]: that writer was
# carried or put off by --carry (carry.sh, carry_step; counted there, not in
# skips). LANE_SKIPPED_FIRST[NAME]: that writer is in first.sh's list
# (first_pulled counts it). ONLY_PULLER_LEFT: whether the row that pulls a
# writer is itself left out by --only (the writer then runs only if its own
# title matches).
declare -A LANE_SKIPPED=() LANE_SEEN=() LANE_SKIPPED_ONLY=() LANE_SKIPPED_CARRY=()
# 1 when the collector refused the declared rows (its own row is red): a
# reader's lane may then have no writer, and the plan goes on.
ROWS_REFUSED=0
LANE_PULL=0
ONLY_PULLER_LEFT=1
# lane_skipped <uses> <marks> <label> <key> <needs> <needs how> <command...>
lane_skipped() {
  local u saved
  saved=$(printf '%q ' "$@")
  for u in $1; do
    case "$u" in w:tree) ;; w:?*) LANE_SKIPPED[${u#w:}]=$saved LANE_SEEN[${u#w:}]=1; unset "LANE_SKIPPED_ONLY[${u#w:}]" "LANE_SKIPPED_CARRY[${u#w:}]" "LANE_SKIPPED_FIRST[${u#w:}]" ;; esac
  done
}
# lane_writers <label> <uses>: before the planned row <label>, the skipped
# writers of the lanes it reads; then its own writes replace the lanes'.
lane_writers() {
  local label=$1 u name saved scopes=$ROW_SCOPES
  local -a w
  for u in $2; do
    case "$u" in r:tree | w:?*) continue ;; esac
    name=${u#r:}
    if [ -n "${LANE_SKIPPED[$name]+x}" ]; then
      eval "w=(${LANE_SKIPPED[$name]})"
      unset "LANE_SKIPPED[$name]"
      ROW_SCOPES=${w[1]} ROW_USES=${w[0]} ROW_KEY=${w[3]} ROW_NEEDS=${w[4]} ROW_NEEDS_HOW=${w[5]} LANE_PULL=1
      if [ -n "${LANE_SKIPPED_ONLY[$name]+x}" ]; then
        only_left_n=$((only_left_n - 1))
      elif [ -n "${LANE_SKIPPED_CARRY[$name]+x}" ]; then
        carry_taken "${w[2]}"
      elif [ -n "${LANE_SKIPPED_FIRST[$name]+x}" ]; then
        first_pulled "$name"
      else
        skips=$((skips - 1))
      fi
      saved=$only_left_n
      step "${w[2]}" "${w[@]:6}"
      [ "$only_left_n" -gt "$saved" ] ||
        queue_line "      (planned for '$label': it reads lane $name, which that row writes)"
      ROW_SCOPES=$scopes
    elif [ -z "${LANE_SEEN[$name]+x}" ] && [ "$ROWS_REFUSED" -eq 0 ]; then
      echo "check.sh: '$label' reads lane $name, and no row before it writes it" >&2
      exit 2
    fi
  done
  lane_written "$2" "$label"
}
# lane_written <uses> <label>: the row <label> is the last writer of the
# lanes it writes; no skipped one is left to pull.
lane_written() {
  local u
  for u in $1; do
    case "$u" in w:tree) ;; w:?*) unset "LANE_SKIPPED[${u#w:}]" "LANE_SKIPPED_ONLY[${u#w:}]" "LANE_SKIPPED_CARRY[${u#w:}]" "LANE_SKIPPED_FIRST[${u#w:}]"; LANE_SEEN[${u#w:}]=1 LANE_HOLDS[${u#w:}]=$2 ;; esac
  done
}
