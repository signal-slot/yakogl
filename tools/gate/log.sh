# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The log's entries in the script's order and the outcomes that are not a
# row's verdict: a line of text, a gap, a self-test's row, the scopes of a
# feature set. A part of tools/check.sh.

# The log is a list of entries in the script's order: rows, and the lines
# about rows that did not run (`skip`, `gap`, `plan`). Each entry is a file
# under $ROWS named by its number; `n.done` says it is complete, and
# flush_entries prints the complete entries in order, stopping at the first
# that is not. So the log reads the same whether the rows ran one at a time
# or many at once (--jobs below), and a red row's output stays under its own
# FAIL line.
entries=0
shown=0
# queue_line <text>: an entry that is only a line of text.
queue_line() {
  entries=$((entries + 1))
  printf '%s\n' "$*" > "$ROWS/$entries.line" && : > "$ROWS/$entries.done"
  flush_entries
}

# A row that could not run is its own outcome, never folded into ok or failed:
# `gap <what was not checked>` prints it, counts it, and makes the gate red,
# because a skipped step that looks green is how a blind spot is born.
oks=0
fails=0
gaps=0
gap() {
  local text
  if is_clippy_row "$*"; then
    if wanted; then clippy_left "$*"; else skip "$*"; fi
    return
  fi
  if ! wanted; then skip "$*"; return; fi
  only_left "$*" && return
  if [ "${YAKOGL_CHECK_PLAN-}" = reach ]; then
    # what reaches the row, as a plan row says it (step below), the globs
    # step's own in step; the words of the text name no function, so the
    # row definitions that reach this function reach no more
    local g=$ROW_READS
    [ -z "${row_reads+x}" ] || g=$row_reads
    printf -v text '\033[33mgap   %s\033[0m\treach %s; tests%s; globs%s' "$*" "$ROW_SCOPES" \
      "${ROW_TESTS:+ $ROW_TESTS}" "${g:+ $g}"
  else
    printf -v text '\033[33mgap   %s\033[0m' "$*"
  fi
  queue_line "$text"
  gaps=$((gaps + 1))
  rc=1
}

# no_board_env <command...>: the command without the board and image
# variables an operator's or a farm host's shell exports. The board and CTS
# self-tests (tools/board_selftest.sh, tools/cts/cts-selftest.sh with
# images-selftest.sh) drive tools/board.sh and the image builders
# (tools/cts/*.sh), which read them: BOARD and BOARD_* (BOARD_UART,
# BOARD_HOST, BOARD_BOOT, BOARD_MUSTPASS, ...), TREE_* (TREE_IMAGE,
# TREE_IMAGE_DIR, TREE_ROWS, ...), SEL, REC_SINK, NAMES, DEQP_*, IMX8MP_*
# (IMX8MP_BOARD, IMX8MP_OUT, ...), PI4_*, PI5_*, NETBOOT_*, UART_ADDR,
# UART_REAL, RUN_BOUND, RETURN_BOUND, LOCK, LOCK_WAIT, HOLD_MAX, LEASE_HELD,
# GM_ROWS, MMC_STAGED, REBOOTED, NO_CONSOLE_WHY, WDOG_SELF_ARM, ZEPHYR_* and
# WEST_* (the output directories derive from them), YAKOGL_DIR,
# YAKOGL_TOOLS (board_selftest builds its own), GLMARK2_SRC, HAL_NXP_DIR,
# X2SC_*, RESOURCE_*. Junk values of these exported on a host failed 12 of
# board_selftest's 341 checks (2026-11-10). The self-tests unset most of these themselves;
# this keeps a variable a later board.sh change reads from reaching them
# first. PATH, HOME, TMPDIR, CTS (cts-selftest's VK-GL-CTS checkout) and the
# toolchain's (CARGO_*, RUSTUP_*, RUSTFLAGS) stay.
no_board_env() {
  local v drop=()
  for v in $(compgen -e); do
    case "$v" in
    BOARD | BOARD_* | TREE_* | SEL | REC_SINK | NAMES | DEQP_* | IMX8MP_* | PI4_* | PI5_* | NETBOOT_* | \
      UART_ADDR | UART_REAL | RUN_BOUND | RETURN_BOUND | LOCK | LOCK_WAIT | HOLD_MAX | LEASE_HELD | GM_ROWS | \
      MMC_STAGED | REBOOTED | NO_CONSOLE_WHY | WDOG_SELF_ARM | ZEPHYR_* | WEST_* | YAKOGL_DIR | YAKOGL_TOOLS | \
      GLMARK2_SRC | HAL_NXP_DIR | X2SC_* | RESOURCE_*) drop+=(-u "$v") ;;
    esac
  done
  env "${drop[@]+"${drop[@]}"}" "$@"
}

# selftest_row <path>: a self-test that takes no argument, without the board
# variables and with a temporary directory of its own under the gitignored
# build/ (several refuse to write under /tmp or without TMPDIR), removed when
# the self-test is over. The directory is made by mktemp for this row only:
# a fixed build/selftest/<name>, emptied with `rm -rf` when a row started,
# was the same for every check.sh in the checkout, so a second run removed
# the files of the first one's self-test while it ran (issue #25435;
# tools/check_run_dirs_selftest.sh). Exit 77 is the self-test saying a host
# input it needs is missing (no cc, for one): the row is a gap, not a pass
# and not a failure of the code, as the v3d71 row's check71.d scripts; the
# marker file tells run_row (tools/check_pool_selftest.sh pins it).
selftest_row() {
  local t=$1 tmp run=bash status=0
  case "$t" in *.py) run=python3 ;; esac
  mkdir -p build/selftest || return 1
  tmp=$(mktemp -d "$PWD/build/selftest/${t//\//_}.XXXXXX") || return 1
  no_board_env env TMPDIR="$tmp" "$run" "$t" || status=$?
  rm -rf "$tmp"
  if [ "$status" -eq 77 ] && [ -n "${ROW_SEQ-}" ]; then
    echo "check.sh: $t exited 77: a host input it needs is missing, so the row is a gap (not a pass)"
    : > "$ROWS/$ROW_SEQ.gap"
  fi
  return "$status"
}

# The scopes a cargo feature set reaches: its GPU (vivante-st turns
# gpu-vivante on, Cargo.toml), and the precompiled tier.
# The answer is in CONFIG_SCOPES, not on stdout: a command substitution would
# start a process for each of the hundreds of rows that name a feature set.
config_scopes() {
  local out=""
  case "$1" in *gpu-powervr*) out="pvr" ;; *gpu-vivante* | *vivante-st*) out="vivante" ;; *gpu-v3d*) out="v3d" ;; *gpu-mali*) out="mali" ;; esac
  case "$1" in *precompiled-shaders*) out="$out precompile" ;; esac
  CONFIG_SCOPES=$out
}
