# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The pool of --jobs: the weights file, the jobserver shared with cargo
# and the budget of memory the compilers book. A part of tools/check.sh.

# The pool: --jobs N or YAKOGL_CHECK_JOBS=N runs up to N rows at once. The
# default is 1, the rows one after another.
#
# The rows at once are also bounded by the cores they use. Each row has a
# weight, the cores it keeps busy, and the pool starts the next row only
# while the weights of the running rows and its own add up to no more than
# the cores (YAKOGL_CHECK_POOL_CORES, default nproc). One count of rows was
# wrong for the two kinds of rows a gate has (issue #25313; CI runs
# 47806067916, 47785156758, 47677217403, 8 cores, 4 rows): in the first
# ~1,240 s four whole-suite test rows ran and the CPU was full (load1 14 to
# 15, CPU pressure 51-55 %); in the ~3,500 s after them four one-core rows
# ran, load1 2 to 5, and half the cores were idle. "--jobs 8" alone would
# also put eight whole-suite rows at once on the full CPU.
#
# The weight comes from what the row runs (row_weight), not from a list of
# rows:
#   - a whole-suite test row (cargo_test that names no target: every test
#     binary of a feature set) weighs a quarter of the cores. One alone does not fill the machine: its build has long
#     stretches of one compiler. On 8 cores a run of every row (docs/ci.md,
#     section 1) took 1174 s one row at a time, 877 s with two and 547-593 s
#     with four; and four whole-suite rows at once fill the CPU (above). So
#     four of them run at once, as before, and nothing beside them. Their
#     compilers share the jobserver and the memory slots with every other
#     row's, as before.
#   - a Zephyr image row (zephyr_*: west, cmake, ninja) weighs 2: four of
#     them at once held load1 5 to 9 on 8 cores (run 47806067916).
#   - every other row weighs 1: a script, a self-test, a row of one test
#     target, a cargo build or clippy (their compilers take jobserver
#     tokens, which bound them already). Four of them at once held load1 2
#     to 5 (the same runs).
#   - a row that starts several processes itself says so in a `weight N`
#     line before its step (`weight:` in a check.rows block), with the
#     measurement in its comment.
# A weight above the cores counts as the cores, so such a row runs alone.
#
# The pool starts the rows in the script's order and never lets a later row
# pass one that waits: a heavy row that does not fit waits for running rows
# to end, and no row behind it starts meanwhile. So it starts at the latest
# when every earlier row has ended; it is never starved by a stream of light
# rows. The price is cores left idle while it waits, at most the length of
# the longest earlier row. A row that waits for its lanes (`uses`, below)
# holds its weight meanwhile, as it held its place in the pool before.
#
# Each row's line of build/check-times also gives its CPU seconds (cpu_s,
# its processes' user and system time), so a weight can be checked against
# what the row used (cpu_s / ran is its mean of cores busy).
#
# Rows that share a path say so in a `uses` line just before the step:
# `w:NAME` writes it, `r:NAME` reads it. A row starts after the last earlier
# row that wrote a NAME it uses, and a writer also after every earlier
# reader, so rows on one path keep the script's order and the other rows
# overlap. Every row reads `tree`, the checkout; a row that edits the
# checkout (a self-test's probe files) writes it, and so runs alone.
# cargo's lock on a target directory already serializes two builds in it; a
# `uses` line is for a path two rows can leave different: a binary or an
# archive cargo copies out under a fixed name for whatever features built it
# last, a generated file another row reads, a scratch directory. <target> is
# the build's own directory (cargo_build, tools/gate/cargo.sh): check.sh's
# cargo builds each feature set in a directory of its own, and so does a
# script that sources that file; a script's plain cargo builds in $GATE_TARGET.
# The names:
#
#   tree            the checkout
#   precompile-bin  <target>/debug/yakogl-precompile: tools/precompile/prove.sh
#                   builds it per feature set in $GATE_TARGET
#   tier-tables     build/precompiled/check-{powervr,gc7000}.rs (made for
#                   its readers: FOR_READERS, below)
#   precompile-test-tmp  build/test-tmp/precompile-*, yakogl-precompile-list-*
#                   (fixed paths yakogl-precompile's tests write)
#   capi-debug      <target>/debug/libyakogl_capi.a of CAPI_BUILD (tools-capi.sh)
#                   (api_coverage.py reads it)
#   release         <target>/release/libyakogl.rlib and libyakogl_capi.a
#                   (the no-table and no-knob rows)
#   rgx-target      build/pvr-check/rgx-target
#   v3d-mesa        build/v3d-check/mesa and build/v3d-check/tmp
JOBS=${YAKOGL_CHECK_JOBS:-1}
[[ $JOBS =~ ^[1-9][0-9]*$ ]] || { echo "check.sh: --jobs/YAKOGL_CHECK_JOBS '$JOBS' is not a count"; exit 2; }
POOL_CORES=${YAKOGL_CHECK_POOL_CORES:-$(nproc)}
[[ $POOL_CORES =~ ^[1-9][0-9]*$ ]] || { echo "check.sh: YAKOGL_CHECK_POOL_CORES '$POOL_CORES' is not a count"; exit 2; }
# The weight of each running row of the pool, by its pid.
declare -A POOL_W=()

# The compilers' memory. Every compiler cargo starts (rustc, and clippy-driver
# under `cargo clippy`) goes through tools/check_rustc_slot.py (RUSTC_WRAPPER),
# which waits until the memory budget has room for it: the compilers at once
# never book more than the budget. Without a bound each cargo starts one
# compiler per core: on 2026-10-13 runner C (16 threads, 16 GB, no swap) ran
# about ten clippy-drivers of 1 to 1.6 GB under four rows, ran out of memory
# and hung for two hours (its kernel log: "Out of memory: Killed process ...
# (clippy-driver)"). The budget is MemAvailable at the start less MEM_KEEP_MB
# (2048) for everything that is not a compiler: the test binaries, cargo,
# nextest, the shells (YAKOGL_CHECK_MEM_BUDGET_MB sets it instead; the
# self-tests do). A compiler books what its class needs: the classes are a
# table of measured peaks per crate of the library and kind of compile in
# the wrapper (the Mali code generator's unit-test binary about 2.2 GB, a
# test crate about 0.5 GB), and a compile above its class is named in the
# summary (over_class), so the table is measured again when it grows.
# Until issue #25313's measurement every compiler but a test crate or a build
# script booked a whole 3072 MB slot: the library's unit-test binary less than
# it uses (3,329 MB in run 47677217403), the library and the small crates far
# more.
#
# The slots are held by the compilers, never by the rows. Until issue #25313
# a pool row held a jobserver token for its whole life, also while it waited
# for cargo's build lock, for another row or for its test binaries; with 4
# rows and 3 slots the cargo that compiled had no token to spare and ran one
# rustc on one thread, and the gate compiled on one core of eight (3 to 5
# hours for a pull request that reached every row).
#
# The jobserver is for the compilers' threads: a GNU make jobserver with one
# token per core, which every cargo of the run shares (cargo -j and rustc's
# parallel code generation take its tokens). So one cargo can use every core
# that is free, and the rows' cargos together use no more than the cores.
# A jobserver already in the environment (check.sh under make -j, or a
# self-test's check.sh inside a row) is used as it is, with the outer run's
# slots when the outer run is a check.sh.
# Diagnostics cargo stored from an earlier build whose jobserver could not be
# opened. cargo keeps a unit's compiler diagnostics in the target directory
# (.fingerprint/<unit>/output-*, or <pkg>/<hash>/fingerprint/output-* in the
# build-dir layout of Cargo 1.100.0 and later, which has no .fingerprint
# directory) and prints them again on every later build
# while the unit is fresh, so one such build makes every row that builds the
# unit red, in every later run, until the source changes. They are removed
# here, before any row: a build that still cannot open its jobserver says so
# again in its own output, and that stays a red row. Only the outermost run
# does it (the arm below that makes the jobserver): a nested check.sh would
# edit files that the sibling rows' cargo writes at the same time, and a
# write between the read and the rename of `sed -i` is lost. A self-test in a
# row starts its check.sh without the jobserver, so as an outermost one: the
# outer run leaves the name of the directory it has been through in
# YAKOGL_CHECK_PURGED, and that one is not walked again (a gate's target
# directory takes minutes on a busy disk, at every such start). Every file it
# edits is named. The match is the JSON field of rustc's diagnostic, so a
# diagnostic whose source snippet only contains the words is kept.
purge_cached_jobserver_warnings() {
  local tgt=${CARGO_TARGET_DIR:-target} f n=0
  local pat='"message":"failed to connect to jobserver from environment variable'
  [ -d "$tgt" ] || return 0
  tgt=$(realpath "$tgt")
  [ "$tgt" != "${YAKOGL_CHECK_PURGED-}" ] || return 0
  export YAKOGL_CHECK_PURGED=$tgt
  while IFS= read -r -d '' f; do
    sed -i "\\#$pat#d" "$f" && n=$((n + 1)) && echo "check.sh: purged the cached jobserver diagnostic from $f"
  done < <(find "$tgt" \( -path '*/.fingerprint/*' -o -path '*/fingerprint/*' \) -name 'output-*' -type f \
    -exec grep -l -Z -F "$pat" {} + 2>/dev/null)
  [ "$n" -eq 0 ] || echo "check.sh: removed cached 'failed to connect to jobserver' diagnostics of an earlier build from $n file(s) under $tgt"
}
JS_OWN=0
case " ${CARGO_MAKEFLAGS-} ${MAKEFLAGS-} " in
*--jobserver-auth=*) ;;
*)
  avail=$(awk '/^MemAvailable:/ { print int($2 / 1024) }' /proc/meminfo)
  [[ $avail =~ ^[0-9]+$ ]] || { echo "check.sh: no MemAvailable in /proc/meminfo"; exit 2; }
  MEM_KEEP_MB=2048
  budget=${YAKOGL_CHECK_MEM_BUDGET_MB:-$((avail > MEM_KEEP_MB ? avail - MEM_KEEP_MB : 1))}
  [[ $budget =~ ^[1-9][0-9]*$ ]] || { echo "check.sh: YAKOGL_CHECK_MEM_BUDGET_MB '$budget' is not a count of MB"; exit 2; }
  # The FIFO is outside the checkout. Under build/ it went when the next job's
  # actions/checkout ran `git clean -ffdx` beside a gate that an earlier
  # cancel had orphaned (ps: tools/check.sh alive, its build/check/tests-<pid>
  # gone): that gate's cargo then started rustc with a jobserver it could not
  # open, and rustc's warning "failed to connect to jobserver" was stored in
  # the shared target directory and replayed to every later build of the unit
  # (docs/ci.md; the 7 V3D test rows of run 39062794102, 2026-10-18). That the
  # clean removed the FIFO is INFERRED from those three observations (the
  # orphan alive, its tests-<pid> gone, the pid in the warning not the run's);
  # the removal itself was not observed. A run's directory holds a lock for the
  # run's lifetime, so that the next run sweeps only the directories whose
  # lock is free. The directory gets its name only once its lock is held
  # (made as yakogl-check-jsnew.*, locked, then renamed): a sweep of a run
  # that starts at the same moment found the lock file before the owner held
  # it, took it and removed the directory (the scope self-test's plans, which
  # start check.sh many times at once: "mkfifo: ... No such file or
  # directory").
  #
  # Outside the checkout whatever TMPDIR is (issue #25435). A TMPDIR inside
  # it is common: selftest_row gives each self-test one under build/, and a
  # self-test that starts a check.sh (tools/check_pool_selftest.sh) passed
  # it on, so that run's FIFO was in the checkout. Anything that removes
  # files there while the run lives (the next job's `git clean -ffdx`, a
  # person's `rm -rf build`) removes the FIFO; each rustc that cargo starts
  # after that cannot open it, warns "failed to connect to jobserver", and
  # cargo stores the warning in the target directory, which the run may
  # share with the gate (CARGO_TARGET_DIR is inherited). Then /tmp: a FIFO
  # holds no data, so the size of /tmp does not matter.
  JS_TMP=$(realpath -m "${TMPDIR:-/tmp}")
  case "$JS_TMP/" in "$(realpath "$PWD")/"*) JS_TMP=/tmp ;; esac
  for d in "$JS_TMP"/yakogl-check-jsnew.*; do
    # a run that stopped between making and naming its directory
    d_pid=${d##*/yakogl-check-jsnew.}
    d_pid=${d_pid%%.*}
    [ -d "$d" ] && ! kill -0 "$d_pid" 2>/dev/null && rm -rf "$d"
  done
  for d in "$JS_TMP"/yakogl-check-js.*; do
    [ -d "$d" ] || continue
    if [ -e "$d/lock" ]; then
      # The owner holds a lock on this file for as long as it runs (below); a
      # directory whose lock can be taken has no owner. A pid check alone
      # would take a recycled pid for a live run.
      # stderr first: another sweep may remove the directory between the test
      # and the open, and the failed open must not report into the log.
      (flock -n 8) 2>/dev/null 8< "$d/lock" && rm -rf "$d"
    else
      # Made before the owner took the lock, or by a check.sh that had none.
      d_pid=${d##*/yakogl-check-js.}
      d_pid=${d_pid%%.*}
      kill -0 "$d_pid" 2>/dev/null || rm -rf "$d"
    fi
  done
  JS_DIR=$(mktemp -d "$JS_TMP/yakogl-check-jsnew.$$.XXXXXX") || { echo "check.sh: cannot make a directory for the jobserver in $JS_TMP"; exit 2; }
  trap 'rm -rf "$JS_DIR"' EXIT
  exec 7> "$JS_DIR/lock" && flock -n 7 || { echo "check.sh: cannot lock $JS_DIR/lock"; exit 2; }
  d=$JS_TMP/yakogl-check-js.${JS_DIR##*/yakogl-check-jsnew.}
  mv -T "$JS_DIR" "$d" || { echo "check.sh: cannot rename $JS_DIR to $d"; exit 2; }
  JS_DIR=$d
  # A FIFO and not inherited file descriptors (--jobserver-auth=N,M): the
  # rows run through tools that close descriptors above 2 (common-tally
  # starts its commands through Python's subprocess), and a cargo started
  # under it warned "failed to connect to jobserver". A path survives that.
  JS_FIFO=$JS_DIR/jobserver
  mkfifo "$JS_FIFO" && exec 9<> "$JS_FIFO" || { echo "check.sh: cannot make the jobserver $JS_FIFO"; exit 2; }
  CORES=$(nproc)
  # One token per core, less the one each cargo has without a token (the
  # GNU make convention for -jN).
  [ "$CORES" -le 1 ] || printf '%*s' "$((CORES - 1))" '' | tr ' ' + >&9
  export MAKEFLAGS="-j$CORES --jobserver-auth=fifo:$JS_FIFO" CARGO_MAKEFLAGS="-j$CORES --jobserver-auth=fifo:$JS_FIFO"
  # The budget's units: a lock file each, in $JS_DIR/slots
  # (tools/check_rustc_slot.py). A RUSTC_WRAPPER the caller set is kept,
  # run by the slots' wrapper.
  # A check.sh started inside a row of another one (a self-test's, with the
  # jobserver variables removed) finds the outer run's slots' wrapper in
  # RUSTC_WRAPPER. That one is not kept: its inner wrapper is the outer run's.
  # Kept, each compiler went through the wrapper twice, on the same slots
  # (the outer YAKOGL_CHECK_* variables are replaced below), and the second
  # waited for the units the first held for it: with room for one, for ever (PR
  # #25319's gate, run 47630483538: the pool self-test's one-slot demo, 3 h
  # 56 min without a line until the job's limit).
  inner=${RUSTC_WRAPPER-}
  [ "${inner##*/}" != check_rustc_slot.py ] || inner=${YAKOGL_CHECK_INNER_WRAPPER-}
  mkdir "$JS_DIR/slots" || { echo "check.sh: cannot make $JS_DIR/slots"; exit 2; }
  export YAKOGL_CHECK_INNER_WRAPPER=$inner YAKOGL_CHECK_JS_FIFO=$JS_FIFO \
    YAKOGL_CHECK_SLOTS_DIR=$JS_DIR/slots YAKOGL_CHECK_MEM_BUDGET_MB=$budget RUSTC_WRAPPER=$PWD/tools/check_rustc_slot.py
  JS_OWN=1
  # The compilers a row can have at once, for lockwait_summary: as many of the
  # largest class of a whole-suite row's but the Mali's (the shader back
  # ends' unit-test binary) as the budget holds, at most one per core.
  SLOTS=$(YAKOGL_CHECK_MEM_BUDGET_MB=$budget tools/check_rustc_slot.py --fit shaderc-unit-test) || exit 2
  [ "$SLOTS" -le "$CORES" ] || SLOTS=$CORES
  echo "check.sh: compilers book at most $budget MB ($avail MB available, $MEM_KEEP_MB MB kept back; classes in tools/check_rustc_slot.py), $CORES cores; $CORES jobserver tokens for the compilers' threads"
  [ -n "${YAKOGL_CHECK_ROW_DEFS-}" ] || purge_cached_jobserver_warnings
  ;;
esac
