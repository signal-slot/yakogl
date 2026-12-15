#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The checks that read the whole tree and need no toolchain and no dependency
# layout: python3 and git only; they take seconds. Two
# pull requests can each pass them and the tree of both fail (a row declared
# in two check.rows files, a file one adds that a row of the other reads):
# only a run on main sees that. .github/workflows/main-watch.yml runs this
# first, before it prepares the environment, so such a break is red whatever
# the state of the runner's dependency layout.
#
# Every check runs; the exit status is 1 when one failed, and each failed
# check is named on a line that starts with "FAIL".
#
# What it does not see: a break that shows only inside tools/check.sh's rows
# (a self-test that starts check.sh, a test). Those are main-watch's rows and
# the nightly.
set -u
cd "$(dirname "$0")/../.." || exit 2

rc=0
run() { # run <name> <command...>
  local name=$1 out
  shift
  if out=$("$@" 2>&1); then
    echo "ok    $name"
  else
    echo "FAIL  $name"
    printf '%s\n' "$out" | sed 's/^/      /'
    rc=1
  fi
}

run "check.rows: the rows the files declare (check_rows.py --blocks)" python3 -I tools/check_rows.py --blocks
run "source rules (source_rules.py)" python3 -I tools/source_rules.py
exit "$rc"
