# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# A test row: cargo_test, its cache of the binaries that passed, the tree
# key of what the tests read, the tests a file declares against those that
# ran, and nextest. A part of tools/check.sh.

# The target directories, one per build, and check.sh's cargo (cargo_build,
# cargo_target, cargo): tools/gate/cargo.sh, sourced above, which a row's
# script sources too.
cargo_state

# A test row: cargo_test <cargo test arguments> [-- <harness arguments>]
#
# `cargo test` runs a row's test binaries one after another, so a row took
# the sum of its binaries' times on one core (docs/ci.md, section 1: 405 s
# for 53 binaries, the slowest 78 s). cargo_test builds the binaries
# (`--no-run`), then runs them itself, YAKOGL_CHECK_TEST_JOBS at a time
# (default: every core). Each binary's harness still runs its own tests in
# parallel. Every binary runs, whatever the others do (cargo's
# --no-fail-fast). Each binary's output goes to its own file under
# build/check/tests-<pid>/logs/; the row prints all of them in cargo's order, so a
# row that greps the output reads what `cargo test` printed. A failing
# binary is named at the end with its log.
#
# A binary that already passed on main is not run again. Its key is the
# sha256 of its bytes, the arguments it gets, its directory, the
# environment (test_env_key) and the tracked files the tests read at run
# time (test_tree_key). An entry for the key in YAKOGL_TEST_OK holds the
# main commit that recorded it and the binary's log, which the row prints
# instead. Entries are written only when YAKOGL_CHECK_RECORD=<commit> is
# set: the gate's run on main sets it, a pull request's run never does.
# A row prints `skip   <binary> (passed on main <commit>)` for each binary
# it did not run, outside the row's captured output, so the log says it.
#
# Leading `env NAME=value...` arguments are exported first (the tier rows'
# table), because `env` cannot run a shell function.
exec 3>&1
TEST_OK_DIR=$(realpath -m "${YAKOGL_TEST_OK:-${CARGO_TARGET_DIR:-target}/../test-ok}")
TEST_JOBS=${YAKOGL_CHECK_TEST_JOBS:-$(nproc)}
# cargo-nextest when the host has it (YAKOGL_CHECK_NEXTEST=0 turns it off):
# it runs each test as its own process across all binaries of the row, so
# a binary's tests spread over the cores too. Without it, the binaries run
# concurrently as below. A row that reads libtest's output (`--libtest`) or
# passes harness arguments always runs the binaries itself. The runner is
# part of the cache key: a pass under one runner says nothing about the
# other (nextest runs every test in a fresh process, libtest shares one).
NEXTEST_VERSION=
[ "${YAKOGL_CHECK_NEXTEST-}" = 0 ] || NEXTEST_VERSION=$(cargo nextest --version 2>/dev/null | head -1)
TEST_STATE=$TEST_RUN/state
mkdir -p "$TEST_STATE"
: > "$TEST_STATE/counts"

# The environment a test binary runs in, as text: the toolchain, the host C
# compiler (tests/v3d_glmark2_mem.rs compiles C at run time), every line of
# `tools/cts/deps-env.sh --check` with the sha256 of the line's marker when
# it is a file (pco_shc, glslangValidator, the firmware header: a rebuilt
# tool at the same path is a new key), YAKOGL_TEST_ENV_EXTRA, and the value
# of every environment variable a test reads by name (test_env_names).
# Made once per run; rows that run at once may each make it, the same
# text, each through a temporary file of its own.
test_env_names() {
  grep -rhoE --include='*.rs' '(env::var(_os)?|env_set)\("[A-Za-z0-9_]+"\)' src tests tools driver |
    sed -E 's/.*\("([A-Za-z0-9_]+)"\)$/\1/' | sort -u
}
test_env_key() {
  local f="$TEST_STATE/env-key" st name marker v tmp
  if [ ! -s "$f" ]; then
    tmp="$f.tmp.$BASHPID"
    {
      rustc -vV
      echo "cc: $(cc --version 2>/dev/null | head -1)"
      tools/cts/deps-env.sh --check 2>&1 | while read -r st name marker; do
        if [ -f "${marker-}" ]; then
          echo "$st $name $marker sha256=$(sha256sum < "$marker" | cut -c1-64)"
        else
          echo "$st $name ${marker-}"
        fi
      done
      echo "extra: ${YAKOGL_TEST_ENV_EXTRA-}"
      for v in $(test_env_names); do
        if [ -n "${!v+x}" ]; then echo "env $v=${!v}"; fi
      done
    } > "$tmp" || return 1
    mv "$tmp" "$f" || return 1
  fi
  sha256sum < "$f" | cut -c1-64
}

# The files the test binaries read at run time. A binary's bytes already
# hold what it was compiled from (include_str!, #[path]); these are what the
# tests open while they run. Derived from the code (every fs::read,
# read_dir, File::open, Command and path literal in the test code of the
# workspace) and measured: every test binary of every test row of this
# script (580 binaries, 2026-10-12) run under strace opened, inside the
# checkout, these paths and its own scratch under build/test-tmp, and
# nothing else. The tree key row (tree_key_scan below) fails when a path
# literal in test code names a file outside them.
TEST_TREE_PATHS=(
  tools/shaders                                  # the corpus tests and the source lists
  tests/fixtures tests/reference                 # pinned results; the triangle check's tables
  tools/cts/testdata tools/cts/wedge_probe       # tests/temps_survey.rs, usc_survey.rs
  tools/cts/gles2-mustpass.txt tools/cts/gles3-mustpass.txt  # tests/es3_shaderc_infolog.rs reads the GLES3 list
  tools/testdata/record-decode.txt
  driver/tools/pvrlab/gl_test.c                  # yakogl-tools msaarec: the record layout's constants
  driver/zephyr/lib/board/imx8mp/gc_result.h     # yakogl-tools record (these three)
  driver/zephyr/lib/board/include/yakogl_record.h driver/rust/include/yakogl_drivers.h
  driver/rust/tests/gm-record                    # the GM_PAGE page session: yakogl-drivers board, yakogl-tools record
  tools/v3d/tri-shaders     # the V3D chain tests (library)
  driver/src/v3d src/osal third_party/mesa-26.2.1 # tests/v3d_glmark2_mem.rs compiles C with cc
  tools/mali                                     # src/mali/genxml/mesa_tests.rs: gen_pack_rs.py, pack_ref.c
  src/gl/state.rs                                # tests/v3d71_limits.rs reads the GL core's limits
  tests/pvr_vertex_pds_zero.c                    # tests/pvr_vertex_pds_zero.rs builds it with cc
  # tests/v3d71_verify_corpus.rs runs glsl2v3d.py when V3D_SHC is set; the
  # script imports the two Vivante modules and reads gen_gl_test_shaders.py
  tools/v3d/glsl2v3d.py tools/vivante/glsl2vivante.py tools/vivante/es100.py
  driver/tools/pvrlab/gen_gl_test_shaders.py
  # tests/v3d71_mesa_corpus.rs reads the table, and runs the script that
  # remakes it when V3D_SHC is set
  tools/v3d/es100_counts_71.tsv tools/v3d/es100_ref71.sh
  tools/pco_shc/usc_blobs.txt                    # tests/pvr_ld_encode.rs: the programs' words
  # the PowerVR tests that build the driver's PDS and render C with cc
  # (src/pvr/backend_tests.rs a_patched_vertex_program_equals_a_fresh_one,
  # tests/es3_pvr_*_pds.rs, es3_pvr_flatshade.rs, pvr_render_rt4.rs): their
  # C files and what they include (cc -MM), Mesa's being keyed above
  driver/compat/pvr_mesa.h driver/compat/pvr_mesa_pds.c driver/src/pvr/generated
  driver/src/pvr_pds_pixel_event_gen.c driver/src/pvr_pds_pixel_event_gen.h
  driver/src/pvr_pds_render_gen.c driver/src/pvr_pds_render_gen.h driver/src/pvr_render.h
  driver/src/pvr_render_regs.c driver/src/pvr_render_regs.h driver/src/pvr_types.h driver/src/pvr_usc_eot_blob.h
  tests/es3_pvr_divisor_pds.c tests/es3_pvr_divisor_pds_many.c tests/es3_pvr_flatshade_pds.c
  tests/es3_pvr_instanceid_pds.c tests/pvr_render_rt4.c tests/pvr_vertex_pds_patch.c
  tests/pvr_dma_pds_patch.c tests/pvr_state_words_patch.c
  # their cc -I directories: a header there that a keyed file includes
  # later is read too, so the directories, not only today's -MM list
  driver/src driver/compat
  # the V3D 7.1 tests (tests/v3d71_*.rs) compare with the Pi 5's dumps and
  # the shader lists, and read the documents and sources they cite
  tools/v3d/pi5 tools/v3d/gltest-shaders71
  driver/docs/rpi5-v3d71-facts.md docs/notes/pre-study-rpi5.md
  src/v3d/zskeep71.rs src/v3d/backend.rs src/v3d/ffi.rs src/shaderc/online/v3d/select.rs
  # tests/v3d71_nostd_scan.rs reads each file of its FILES list under src/v3d;
  # tests/shaderc71_ref_tables.rs lists tools/v3d for its *_counts_71.tsv
  # tables, and tests/v3d_sim_mesa.rs reads the pin sources, tools/v3d/pin-shaders
  src/v3d tools/v3d
  # tests/pvr_tq_mipmap.rs reads the symbol's Kconfig, CMake and manifest lines
  driver/zephyr/CMakeLists.txt zephyr/CMakeLists.txt capi/yakogl_capi.cmake
  driver/rust/Cargo.toml capi/Cargo.toml src/pvr/Cargo.toml
  # tests/common/board_fact.rs runs tools/board.sh, which sources tools/board/
  tools/board.sh tools/board
  # the paths the tests name by concat!(env!("CARGO_MANIFEST_DIR"), "/..."),
  # "{ROOT}/..." in format!, and .join() chains, and read at run time
  # (include_str! and #[path] ones are in the binary's bytes); the scratch
  # they write, build/test-tmp, is not a tracked input and is not keyed
  docs/notes/v3d71-refusals.md                   # tests/v3d71_gl_table.rs
  driver/samples/zephyr                          # tests/stm32mp2_reserved_memory.rs: the DK overlays (read_dir)
  driver/zephyr/lib/board/stm32mp2               # tests/stm32mp2_reserved_memory.rs: the overlays of the board lib
  driver/src/vivante/hw                          # tests/gc_tiled_regs_mesa.rs, es3_*_gc.rs, gc_*.rs: the *.xml.h headers
  driver/tools/offsetof/ddk-cflags.sh            # driver/rust/src/gpu/pvr/transfer.rs runs it
  src/backend.h                                  # tests/es3_float_surf_abi.rs
  include                                        # tests/v3d_osal_windows.rs: a cc -I directory; tests/osal_query_ids.rs
  src/core/osal                                  # tests/osal_query_ids.rs lists the directory
  src/pvr/backend.rs src/pvr/ffi.rs              # tests/es3_pvr_divisor_pds_many.rs
  src/v3d/ffi71_layout_check.c                   # tests/v3d71_ffi.rs compiles it with cc
  tools/v3d/gltest-shaders71-tex                 # tests/v3d71_gltest_tex_shaders.rs
  tools/v3d/tri-shaders71/ours_passthrough_interp_color.json  # tests/v3d71_tri_shaders.rs
  tools/v3d/tri-shaders71/ours_passthrough_interp_color.h
  tools/vivante                                  # tests/v3d71_ref/mod.rs runs glsl2vivante.py from it
  # the sites the scanner reads since it follows concat!/format!/join forms
  # to the directory (tree-key-scanner-b2): a crate's ../docs, a directory
  # listing, an include path of a cc run, a committed pair (tools/precompile)
  driver/docs                                    # driver/rust golden tests: the T6 and MP25 display dumps
  driver/src driver/compat                       # cc -I directories of the PowerVR PDS tests
  tools/v3d                                      # tests/shaderc71_ref_tables.rs lists the directory
  tools/precompile/describe                      # tools/precompile's describe test
)
# tree_key_scan: the row that checks the list above against the test code
# (tools/check_tree_key_scan.py over TREE_KEY_SCAN_DIRS). The row is
# declared in tools/check.rows; TREE_KEY_ROW is its label for the
# --tree-key-scan mode, which runs it alone. TREE_KEY_SCAN_DIRS are the
# directories whose .rs files it reads (a `*` is one path component).
TREE_KEY_SCAN_DIRS=(src tests tools/yakogl-tools/src tools/precompile/src driver/rust/src 'driver/samples/zephyr/*/check/src')
TREE_KEY_ROW="tools   tree key: every path a test names is under TEST_TREE_PATHS"
tree_key_scan() {
  python3 -I tools/check_tree_key_scan.py --keyed "${TEST_TREE_PATHS[@]}" --scan "${TREE_KEY_SCAN_DIRS[@]}"
}
# The hash of those files (their blob ids; a file changed or added in the
# working tree by its content). Outside git, the glmark2 corpus
# tests/glmark2_corpus.rs reads when an earlier glmark2 row generated it
# (build/glmark2-host/shaders), by content. Left out: the commit and
# `git status`, which yakogl-precompile's tests ask git for; they become the
# mark in a generated table's header, and no test compares a mark with
# anything but another table made from the same tree.
test_tree_key() {
  local f="$TEST_STATE/tree-key" tmp g=build/glmark2-host/shaders
  if [ ! -s "$f" ]; then
    tmp="$f.tmp.$BASHPID"
    {
      tree_listing "${TEST_TREE_PATHS[@]}" || return 1
      if [ -d "$g" ]; then
        find "$g" -type f -print0 | sort -z | xargs -0 -r sha256sum || return 1
      fi
    } > "$tmp.list" || return 1
    sha256sum < "$tmp.list" | cut -c1-64 > "$tmp" && rm -f "$tmp.list" || return 1
    mv "$tmp" "$f" || return 1
  fi
  cat "$f"
}

# The targets of tests/ a whole-suite row builds: those that hold code in
# the row's feature set (docs/ci.md, section 6).
#
# A file of tests/ is a crate of its own, and most open with a crate-level
# `#![cfg(all(feature = "gpu-v3d", ...))]`. Where that is false the crate is
# empty: no item is compiled, the binary holds no test, and running it proves
# nothing. A row that names no target (`cargo test --features F`, or
# `--tests`) still built, linked, hashed and ran one such binary per file:
# on 2026-11-27, 6,361 of the 8,703 test binaries of the nine CONFIGS rows
# and 518 of the 967 of the V3D row. tools/check_live_tests.py reads each
# file's head and names the targets whose cfg is false whatever the host
# (it can only err towards building one); the row then names the others
# (`--lib --test a --test b ...`, or the `--test`s in place of `--tests`).
# A row that names a package, a target or `--all-features` is left as it is,
# and so is every row when the tool cannot tell.
#
# YAKOGL_CHECK_EMPTY_TARGETS=prove (the gate's run on main, gate.yml) checks
# each target the tool calls empty with rustc: the proof of the tool on the
# real tree, once a day, so a wrong reading leaves a test unrun on pull
# requests for a day at most and never silently. The live targets are built as
# above; the empty ones are the modules of one generated crate, compiled with
# the features cargo resolved for the row, which must list no test
# (proved_targets; cargo_test, below; tools/check_live_tests.py --prove). A
# target per file cost a compile, a link and a process each to say the same.
# A file that cannot be a module (--alone) is still built as a target and must
# run no test (empty_targets).
#
# cargo_test's leave_targets (`--leave`) are left out as well: targets whose
# code is the same in every feature set, which an earlier whole-suite row of
# the run builds and runs (the CONFIGS loop, tools/check_live_tests.py
# --same). Not in the prove mode: the run on main builds and runs them in
# every row.
#
# Reads and rewrites cargo_test's cargo_args; sets its empty_targets and
# proved_targets.
EMPTY_TARGETS_MODE=${YAKOGL_CHECK_EMPTY_TARGETS:-skip}
live_test_targets() {
  local a prev="" features="" whole=all split t n=0 left=0 alone called leave=${leave_targets-}
  local -a kept=() default=()
  empty_targets=
  proved_targets=
  for a in "${cargo_args[@]}"; do
    if [ "$prev" = features ]; then
      features="$features,$a"
      prev=
      kept+=("$a")
      continue
    fi
    case "$a" in
    --features | -F) prev=features ;;
    --no-default-features) default=(--no-default-features) ;;
    --tests)
      whole=tests
      continue
      ;;
    -p | --package | --workspace | --all | --exclude | --manifest-path | --all-features | --features=* | -F?* | \
      --lib | --bins | --bin | --bin=* | --test | --test=* | --examples | --example | --example=* | \
      --benches | --bench | --bench=* | --all-targets | --doc) return 0 ;;
    esac
    kept+=("$a")
  done
  split=$(python3 -I tools/check_live_tests.py --split "${default[@]+"${default[@]}"}" "${features#,}" 2>/dev/null) || return 0
  empty_targets=$(printf '%s\n' "$split" | sed -n 's/^empty //p' | tr '\n' ' ')
  called=$(wc -w <<< "$empty_targets")
  # nothing is left to an earlier row on main
  [ "$EMPTY_TARGETS_MODE" != prove ] || leave=
  [ -n "$empty_targets" ] || [[ $leave == *[![:space:]]* ]] || return 0
  [ "$whole" = all ] && kept+=(--lib)
  for t in $(printf '%s\n' "$split" | sed -n 's/^live //p'); do
    case " $leave " in *" $t "*) left=$((left + 1)); continue ;; esac
    kept+=(--test "$t")
    n=$((n + 1))
  done
  if [ "$EMPTY_TARGETS_MODE" = prove ]; then
    # when the tool cannot say which files are no modules, none is taken as one
    # shellcheck disable=SC2086  # the targets are words
    alone=$(python3 -I tools/check_live_tests.py --alone $empty_targets) || alone=$(printf 'alone %s\n' $empty_targets)
    alone=$(printf '%s\n' "$alone" | sed -n 's/^alone //p' | tr '\n' ' ')
    for t in $empty_targets; do
      case " $alone" in *" $t "*) kept+=(--test "$t"); n=$((n + 1)) ;; *) proved_targets+="$t " ;; esac
    done
    # `--tests` with no target left: every target is built, as below
    if [ "$whole" = tests ] && [ "$n" -eq 0 ]; then proved_targets=; return 0; fi
    empty_targets=$alone
    echo "       $n target(s) of tests/ built; $called are called empty in ${features#,}: $(wc -w <<< "$proved_targets") to be proved in one crate, $(wc -w <<< "$alone") that cannot be its modules built and to run no test (tools/check_live_tests.py, YAKOGL_CHECK_EMPTY_TARGETS=prove)" >&3
    cargo_args=("${kept[@]}")
    return 0
  fi
  # `--tests` with no target left has no spelling: the row stays as it was
  if [ "$whole" = tests ] && [ "$n" -eq 0 ]; then return 0; fi
  echo "       $n target(s) of tests/ built; $called hold no code in ${features#,} (tools/check_live_tests.py)" >&3
  [ "$left" -eq 0 ] ||
    echo "       $left target(s) left to an earlier row of the run: their code is the same in every feature set (tools/check_live_tests.py --same): ${leave# }" >&3
  empty_targets=
  cargo_args=("${kept[@]}")
}

# untraced <command...>: in a recording run, the command's programs run
# without the trace (cargo_test's cache keys); else the command as it is.
untraced() {
  if [ -n "$READS_DIR" ]; then (unset LD_PRELOAD; "$@"); else "$@"; fi
}

# row_phase <build|tests> <start>: the seconds since <start> go to the row's
# times (row_times).
row_phase() {
  [ -z "${ROW_SEQ-}" ] ||
    awk -v a="$2" -v b="${EPOCHREALTIME/,/.}" -v w="$1" 'BEGIN { printf "%s\t%.3f\n", w, b - a }' >> "$ROWS_ABS/$ROW_SEQ.phases"
}
cargo_test() {
  local cargo_args=() filter=() harness=() a after_dd=0 value=0 libtest_only=0 leave_targets=
  if [ "${1-}" = --libtest ]; then libtest_only=1; shift; fi
  # --leave "<target>...": targets of tests/ a whole-suite row leaves out
  # because an earlier row of the run builds and runs them, to the same code
  # (live_test_targets; the CONFIGS loop)
  if [ "${1-}" = --leave ]; then leave_targets=$2; shift 2; fi
  if [ "${1-}" = env ]; then
    shift
    while [ $# -gt 0 ] && [[ $1 == [A-Za-z_]*=* ]]; do export "${1?}"; shift; done
  fi
  while [ $# -gt 0 ]; do
    a=$1
    shift
    if [ "$after_dd" -eq 1 ]; then harness+=("$a"); continue; fi
    if [ "$value" -eq 1 ]; then cargo_args+=("$a"); value=0; continue; fi
    case "$a" in
    --) after_dd=1 ;;
    # every binary runs below, whatever the others do
    --no-fail-fast) ;;
    --features | -F | -p | --package | --test | --bin | --example | --bench | --profile | --target | \
      -j | --jobs | --manifest-path | --exclude | --color | --config | -Z) cargo_args+=("$a"); value=1 ;;
    -*) cargo_args+=("$a") ;;
    # the test name filter cargo passes to every binary
    *) filter+=("$a") ;;
    esac
  done
  # The test targets the row names with `--test`: a named target that holds
  # no test passes with "running 0 tests" (a file whose #![cfg(feature)] the
  # row's feature list misses), so it is a red row (zero_test_check). Taken
  # before live_test_targets, which adds `--test` for the targets it keeps.
  local named_tests=" " ca prev_t=
  for ca in "${cargo_args[@]}"; do
    [ "$prev_t" = --test ] && named_tests+="$ca "
    prev_t=$ca
  done
  local empty_targets= proved_targets=
  live_test_targets
  local runner=libtest
  [ "$libtest_only" -eq 0 ] && [ "${#harness[@]}" -eq 0 ] && [ -n "$NEXTEST_VERSION" ] && runner=nextest
  # The logs are under the row's number (ROW_SEQ, set by run_row), so rows
  # that run at once never share a directory; a second cargo_test in one row
  # takes the next free suffix.
  local row=${ROW_SEQ:-0} k=1
  while [ -e "$TEST_RUN/logs/$row" ]; do k=$((k + 1)); row=${ROW_SEQ:-0}.$k; done
  local logs="$TEST_RUN/logs/$row" alogs="$PWD/$TEST_RUN/logs/$row"
  mkdir -p "$logs" || return 1
  local listing t_build=${EPOCHREALTIME/,/.}
  listing=$(cargo test --no-run --message-format=json-render-diagnostics "${cargo_args[@]}") || {
    echo "cargo_test: the build failed (cargo test --no-run ${cargo_args[*]})"
    echo "0 0" >> "$TEST_STATE/counts"
    row_phase build "$t_build"
    return 1
  }
  # The targets called empty, in one crate (live_test_targets). Its lines
  # `wrong <target> <why>` are failures of the row, with the binaries' below;
  # so is a proof that could not be made. Its dep-info names the files it
  # read, for the reads record: rustc is traced too, as a unit cargo builds.
  local failed=() proved=0
  if [ -n "$proved_targets" ]; then
    local proof proof_rc t_proof=${EPOCHREALTIME/,/.} proof_dir=$PWD/$TEST_RUN/empty/$row
    proved=$(wc -w <<< "$proved_targets")
    # shellcheck disable=SC2086  # the targets are words
    proof=$(printf '%s\n' "$listing" | python3 -I tools/check_live_tests.py --prove "$proof_dir" $proved_targets 2>&1)
    proof_rc=$?
    if [ "$proof_rc" -eq 0 ]; then
      awk -v a="$t_proof" -v b="${EPOCHREALTIME/,/.}" -v n="$proved" 'BEGIN { printf "       %d target(s) proved to hold no test, in one crate: %.1fs\n", n, b - a }' >&3
    else
      mapfile -t failed < <(printf '%s\n' "$proof" |
        sed -n 's/^wrong \([^ ]*\) \(.*\)$/\1 (test): tools\/check_live_tests.py calls it empty in this feature set and \2/p')
      [ "$proof_rc" -eq 1 ] && [ "${#failed[@]}" -gt 0 ] ||
        failed+=("of the $proved targets called empty: the proof that they hold no test could not be made: $proof")
    fi
    [ -z "$READS_DIR" ] || [ -z "${ROW_SEQ-}" ] || echo "d $proof_dir/empty.d" >> "$READS_DIR/deps/$ROW_SEQ"
  fi
  row_phase build "$t_build"
  local t_tests=${EPOCHREALTIME/,/.}
  # executable, package directory, target name, kind, source path; cargo's order
  local bins
  bins=$(printf '%s\n' "$listing" | python3 -c '
import json, os, sys
seen = set()
for line in sys.stdin:
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if m.get("reason") != "compiler-artifact" or not m.get("executable") or not m["profile"]["test"]:
        continue
    if m["executable"] in seen:
        continue
    seen.add(m["executable"])
    t = m["target"]
    print("\t".join([m["executable"], os.path.dirname(m["manifest_path"]), t["name"], "/".join(t["kind"])]))
') || return 1
  # A recording run: the dep-info of every unit of this tree the build made
  # or found fresh, and the build scripts' outputs (their rerun-if-changed
  # inputs). A fresh unit runs no compiler, so the trace alone would not see
  # its sources (tools/check_reads.py).
  if [ -n "$READS_DIR" ] && [ -n "${ROW_SEQ-}" ]; then
    printf '%s\n' "$listing" | env -u LD_PRELOAD python3 -I -c '
import json, os, sys
for line in sys.stdin:
    try:
        m = json.loads(line)
    except ValueError:
        continue
    if not m.get("package_id", "").startswith("path+"):
        continue
    if m.get("reason") == "compiler-artifact":
        for f in m["filenames"]:
            stem = os.path.splitext(os.path.basename(f))[0]
            if stem.startswith("lib") and f.endswith((".rlib", ".rmeta", ".so", ".a")):
                stem = stem[3:]
            d = os.path.join(os.path.dirname(f), stem + ".d")
            if os.path.exists(d):
                print("d " + d)
    elif m.get("reason") == "build-script-executed" and m.get("out_dir"):
        print("b " + os.path.join(os.path.dirname(m["out_dir"]), "output"))
' >> "$READS_DIR/deps/$ROW_SEQ"
  fi
  if [ -z "$bins" ]; then
    echo "cargo_test: cargo listed no test binary for: cargo test ${cargo_args[*]}"
    echo "0 0" >> "$TEST_STATE/counts"
    return 1
  fi
  local envk treek
  # A key that could not be made is a red row, never an empty key.
  #
  # In a recording run the keys are made outside the trace: what they read
  # (every file under TEST_TREE_PATHS, every .rs file for the environment
  # variable names) decides only whether a binary that passed on main runs
  # again, never what the row's binaries do. The record then names what the
  # binaries themselves read (tools/check_reads.py).
  envk=$(untraced test_env_key) && treek=$(untraced test_tree_key) && [ ${#envk} -eq 64 ] && [ ${#treek} -eq 64 ] || {
    echo "cargo_test: the cache key could not be made (env '${envk-}', tree '${treek-}')"
    echo "0 0" >> "$TEST_STATE/counts"
    return 1
  }
  [ "${YAKOGL_CHECK_VERBOSE-}" = 1 ] &&
    echo "key    row $row: env $envk ($TEST_STATE/env-key), tree $treek" >&3
  local i=0 ran=0 cached=0 exe dir name kind label h entry
  local -a labels=() hashes=() states=() exes=() dirs=()
  while IFS=$'\t' read -r exe dir name kind; do
    i=$((i + 1))
    label="$name ($kind)"
    h=$( {
      echo "binary $(sha256sum < "$exe" | cut -c1-64)"
      echo "dir ${dir#"$PWD"}"
      echo "args ${filter[*]} -- ${harness[*]}"
      if [ "$runner" = nextest ]; then echo "runner $NEXTEST_VERSION"; else echo "runner libtest"; fi
      echo "env $envk"
      echo "tree $treek"
    } | sha256sum | cut -c1-64)
    labels+=("$label")
    hashes+=("$h")
    exes+=("$exe")
    dirs+=("$dir")
    entry="$TEST_OK_DIR/$h"
    # A recording run runs every binary: one skipped would read nothing,
    # and the record would not know what it reads when it runs.
    if [ -z "$READS_DIR" ] && [ -s "$entry" ] && [ -f "$entry.log" ]; then
      echo "skip   $label (passed on main $(head -1 "$entry"))" >&3
      [ "${YAKOGL_CHECK_VERBOSE-}" = 1 ] && echo "       key $h" >&3
      cp "$entry.log" "$logs/$i.log" && echo 0 > "$logs/$i.rc"
      states+=(cached)
      cached=$((cached + 1))
      continue
    fi
    [ "${YAKOGL_CHECK_VERBOSE-}" = 1 ] && echo "run    $label key $h" >&3
    states+=(run)
    ran=$((ran + 1))
    [ "$runner" = nextest ] && continue
    while [ "$(jobs -rp | wc -l)" -ge "$TEST_JOBS" ]; do wait -n; done
    (
      cd "$dir" || exit 2
      CARGO_MANIFEST_DIR=$dir "$exe" "${filter[@]}" "${harness[@]}" > "$alogs/$i.log" 2>&1
      echo $? > "$alogs/$i.rc"
    ) &
  done <<< "$bins"
  wait
  echo "$ran $cached" >> "$TEST_STATE/counts"
  if [ "$runner" = nextest ] && [ "$ran" -gt 0 ]; then
    nextest_run "$logs" || return 1
  fi
  # The targets the change edits, once they passed: their tests in other
  # orders (order_runs). One binary's order runs are up to ORDER_ONE +
  # ORDER_THREADS + 1 processes at once, so as many binaries run at once as
  # keep that near YAKOGL_CHECK_TEST_JOBS processes (one at least): the
  # cores. Their memory is booked from the budget by each run (order_runs).
  local t_order=${EPOCHREALTIME/,/.} ordered=0 order_slots
  order_slots=$((TEST_JOBS / (ORDER_ONE + ORDER_THREADS + 1)))
  [ "$order_slots" -ge 1 ] || order_slots=1
  if [ -n "$ORDER_TARGETS" ]; then
    i=0
    while IFS=$'\t' read -r exe dir name kind src; do
      i=$((i + 1))
      [ "${states[i - 1]}" = run ] && [ "$kind" = test ] && [ "$(cat "$logs/$i.rc" 2>/dev/null)" = 0 ] || continue
      case " $ORDER_TARGETS " in *" $name "*) ;; *) continue ;; esac
      ordered=$((ordered + 1))
      while [ "$(jobs -rp | wc -l)" -ge "$order_slots" ]; do wait -n; done
      (
        order_runs "$exe" "$dir" "$alogs/$i.order" "${filter[@]}" > "$alogs/$i.order.txt" 2>&1
        echo $? > "$alogs/$i.order.rc"
      ) &
    done <<< "$bins"
    wait
  fi
  local rc_i
  for ((i = 1; i <= ${#labels[@]}; i++)); do
    if [ "${states[i - 1]}" = cached ]; then
      echo "     Running ${labels[i - 1]}: not run, its log from main"
      cat "$logs/$i.log" 2>/dev/null
    elif [ "$runner" = libtest ]; then
      echo "     Running ${labels[i - 1]}"
      cat "$logs/$i.log" 2>/dev/null
    fi
    rc_i=$(cat "$logs/$i.rc" 2>/dev/null || echo none)
    # a passed binary's order line goes to the log beside the row, as a skip
    # does; a failed one's lines are the row's output
    if [ -e "$logs/$i.order.rc" ]; then
      if [ "$(cat "$logs/$i.order.rc")" = 0 ]; then
        sed "s/^order:/order  ${labels[i - 1]}:/" "$logs/$i.order.txt" >&3
      else
        sed "s/^order:/order  ${labels[i - 1]}:/" "$logs/$i.order.txt"
      fi
    fi
    if [ "$rc_i" != 0 ]; then
      failed+=("${labels[i - 1]}: exit $rc_i, log $logs/$i.log")
    elif [ -e "$logs/$i.order.rc" ] && [ "$(cat "$logs/$i.order.rc")" != 0 ]; then
      failed+=("${labels[i - 1]}: passed in the row's order, failed in another (the order lines above)")
    elif [[ ${labels[i - 1]} == *" (test)" && " $empty_targets" == *" ${labels[i - 1]% (test)} "* ]] &&
      ! grep -qE '^running 0 tests$|^no tests selected in ' "$logs/$i.log"; then
      # YAKOGL_CHECK_EMPTY_TARGETS=prove: the target was called empty
      failed+=("${labels[i - 1]}: tools/check_live_tests.py calls it empty in this feature set and it ran tests, log $logs/$i.log")
    elif [ "${states[i - 1]}" = run ] && [[ ${labels[i - 1]} == *" (test)" ]] &&
      [[ $named_tests == *" ${labels[i - 1]% (test)} "* ]] &&
      zero_test_check "${exes[i - 1]}" "${dirs[i - 1]}" "${labels[i - 1]% (test)}"; then
      failed+=("${labels[i - 1]}: the row named this test target and it holds no test (a feature its #![cfg] needs missing from the row's list?), log $logs/$i.log")
    elif [ "${states[i - 1]}" = run ] && [ -n "${YAKOGL_CHECK_RECORD-}" ] && [ ! -e "$logs/norecord" ]; then
      mkdir -p "$TEST_OK_DIR" &&
        cp "$logs/$i.log" "$TEST_OK_DIR/${hashes[i - 1]}.log.tmp" &&
        mv "$TEST_OK_DIR/${hashes[i - 1]}.log.tmp" "$TEST_OK_DIR/${hashes[i - 1]}.log" &&
        echo "$YAKOGL_CHECK_RECORD" > "$TEST_OK_DIR/${hashes[i - 1]}.tmp" &&
        mv "$TEST_OK_DIR/${hashes[i - 1]}.tmp" "$TEST_OK_DIR/${hashes[i - 1]}"
    fi
  done
  [ "$runner" = nextest ] && [ "$ran" -gt 0 ] && cat "$logs/nextest.log"
  [ "$ordered" -eq 0 ] ||
    awk -v a="$t_order" -v b="${EPOCHREALTIME/,/.}" -v n="$ordered" 'BEGIN { printf "order  %d binaries in other orders: %.1fs\n", n, b - a }' >&3
  row_phase tests "$t_tests"
  if [ "${#failed[@]}" -gt 0 ]; then
    printf 'cargo_test: %d of %d test binaries failed:\n' "${#failed[@]}" "$((${#labels[@]} + proved))"
    printf '  FAILED binary %s\n' "${failed[@]}"
    return 1
  fi
}

# zero_test_check <exe> <dir> <target>: succeeds when the test binary lists no
# test at all (ignored tests count as tests). A target that may be empty is
# named in YAKOGL_CHECK_ZERO_TESTS_OK (space-separated target names; none today).
zero_test_check() {
  [[ " ${YAKOGL_CHECK_ZERO_TESTS_OK-} " == *" $3 "* ]] && return 1
  local n out
  # a binary that cannot list (a harness = false target) is not called empty
  out=$(cd "$2" && CARGO_MANIFEST_DIR=$2 "$1" --list --format terse 2>/dev/null) || return 1
  n=$(printf '%s\n' "$out" | grep -c ': \(test\|benchmark\)$')
  [ "${n:-0}" -eq 0 ]
}

# declared_tests <source>...: the name of every #[test] function the sources
# declare, one per line. A source is
#   <dir>              every .rs file under it, but those of a directory
#                      under it that has a Cargo.toml: that is another
#                      package, whose tests are in its own binary (the
#                      library's parts that are crates of their own,
#                      docs/notes/crate-split-plan.md),
#   <file.rs>          the file,
#   <file.rs>#<item>   one item of the file: the inline `mod <item> {` block
#                      (its nested modules too) or the `#[test] fn <item>`.
# A declaration is a line that is `#[test]` alone, which is how rustfmt
# writes it (the gate's fmt row); its name is on the first `fn` line after
# it. A `//` comment line declares nothing. A module's block ends at the `}`
# under its `mod` line's own indentation (rustfmt again).
# A source that does not exist, or names no test, is a mistake in the list
# and an error, never zero tests. So is a `#[test]` with no `fn` after it.
# The scan is of the text, not of the compiler's view: a test the scan
# misreads does not go unseen, tests_as_declared reports it from one side or
# the other.
declared_tests() {
  local s file item f names
  [ $# -gt 0 ] || { echo "declared_tests: no source given" >&2; return 1; }
  for s in "$@"; do
    file=${s%%#*}
    item=
    [ "$file" = "$s" ] || item=${s#*#}
    if [ -n "$item" ] && ! [[ $item =~ ^[A-Za-z_][A-Za-z0-9_]*$ ]]; then
      echo "$s: '$item' is not the name of a module or a function" >&2
      return 1
    fi
    if [ -n "$item" ] && [ ! -f "$file" ]; then
      echo "$s: an item is named in a file, and $file is not one" >&2
      return 1
    fi
    [ -e "$file" ] || { echo "$s: no such file or directory" >&2; return 1; }
    names=$(find "$file" \( -type d ! -path "$file" -exec test -e '{}/Cargo.toml' \; -prune \) -o \
      \( -type f -name '*.rs' -print \) | LC_ALL=C sort | while IFS= read -r f; do
      awk -v item="$item" -v src="$s" '
        function fail(msg) { print msg > "/dev/stderr"; bad = 1 }
        {
          line = $0
          sub(/^[ \t]+/, "", line)
          sub(/[ \t\r]+$/, "", line)
          if (item != "" && !inmod && line ~ ("^(pub([(][a-z]+[)])? )?mod " item " [{]$")) {
            indent = $0
            sub(/[^ \t].*$/, "", indent)
            inmod = 1
            found++
            next
          }
          if (inmod && $0 == indent "}") inmod = 0
          if (line ~ /^\/\//) next
          if (line == "#[test]") {
            if (pending) fail(FILENAME ":" pending ": #[test] with no fn after it")
            pending = NR
            next
          }
          if (pending && match(line, /(^|[ \t])fn [A-Za-z_][A-Za-z0-9_]*/)) {
            name = substr(line, RSTART, RLENGTH)
            sub(/^.*fn /, "", name)
            pending = 0
            if (item == "" || inmod) print name
            else if (name == item) { found++; print name }
          }
        }
        END {
          if (pending) fail(FILENAME ":" pending ": #[test] with no fn after it")
          if (item != "" && found != 1)
            fail(src ": " found + 0 " item(s) of that name (a `mod " item " {` block or a `#[test] fn " item "`), exactly one is needed")
          exit bad
        }' "$f" || exit 1
    done) || return 1
    [ -n "$names" ] || { echo "$s: no #[test] in it" >&2; return 1; }
    printf '%s\n' "$names"
  done
}

# tests_as_declared <source>...: stdin is the libtest log of one test binary
# (cargo_test prints it, for a binary run now and for one that passed on
# main). Passes when the log's result line says all passed, none failed and
# none ignored, and the tests that passed are the tests the sources declare
# (declared_tests), name by name, a name declared twice having passed twice.
# This is what a pinned count ("exactly N passed") stood for, without the
# number: a test that is no longer compiled, or that the row's filter no
# longer selects, is "declared, did not run"; a test the filter selects from
# a place the row does not list is "ran, no listed source declares it". A
# change that adds or removes a test edits nothing here.
tests_as_declared() {
  local log declared ran results passed named missing extra n
  log=$(cat)
  declared=$(declared_tests "$@" 2>&1) || { printf '%s\n' "$declared"; return 1; }
  results=$(printf '%s\n' "$log" | grep -c '^test result:')
  [ "$results" = 1 ] ||
    { echo "$results 'test result:' line(s); the log of exactly one test binary is expected"; return 1; }
  passed=$(printf '%s\n' "$log" | sed -nE 's/^test result: ok\. ([0-9]+) passed; 0 failed; 0 ignored;.*/\1/p')
  [ -n "$passed" ] ||
    { echo "not 'ok. N passed; 0 failed; 0 ignored': $(printf '%s\n' "$log" | grep '^test result:')"; return 1; }
  ran=$(printf '%s\n' "$log" | sed -nE 's/^test ([^ ]+)( - should panic)? \.\.\. ok$/\1/p')
  named=$(printf '%s\n' "$ran" | grep -c .)
  [ "$named" = "$passed" ] ||
    { echo "the result line says $passed passed, the log names $named passed test(s)"; return 1; }
  missing=$(LC_ALL=C comm -23 <(printf '%s\n' "$declared" | LC_ALL=C sort) <(printf '%s\n' "$ran" | sed 's/.*:://' | LC_ALL=C sort))
  extra=$(LC_ALL=C comm -13 <(printf '%s\n' "$declared" | LC_ALL=C sort) <(printf '%s\n' "$ran" | sed 's/.*:://' | LC_ALL=C sort) | LC_ALL=C sort -u)
  if [ -n "$missing" ]; then
    printf '%s\n' "$missing" |
      sed 's/^/declared, did not run (not compiled, or the filter of the row does not select it): /'
  fi
  # By its path in the binary. When the name also passed from a listed
  # source, the paths of all its tests: the names alone cannot tell which.
  for n in $extra; do
    printf '%s\n' "$ran" | grep -E "(^|::)$n\$" | sed 's/^/ran, no listed source declares it: /'
  done
  [ -z "$missing" ] && [ -z "$extra" ] || return 1
  echo "$passed passed: every #[test] of $*"
}

# One binary's nextest verdict. $1 is nextest's log, $2 the binary id, $3 the
# number of tests nextest selected in it (`cargo nextest list`; a feature set
# can leave a test file with none). Prints the binary's result lines
# (`  PASS [ 0.010s] ( 1/17) <id> <test>`: a status word, then a bracketed
# time, then the id) and returns 0 when every one is PASS, SLOW, SKIP or LEAK,
# 1 when one has another status, 3 when tests were selected and no line names
# the binary: that binary did not report, which is not a pass, and its log
# says so. A binary with no tests selected prints that and returns 0.
nextest_verdict() {
  local lines
  lines=$(grep -E '^ *[A-Z]+ +\[' "$1" | grep -F " $2 ")
  if [ -z "$lines" ]; then
    if [ "$3" = 0 ]; then
      echo "no tests selected in $2"
      return 0
    fi
    echo "no result line for $2 in nextest.log ($3 tests selected; x = nextest listed no count)"
    return 3
  fi
  printf '%s\n' "$lines"
  if grep -qvE '^ *(PASS|SLOW|SKIP|LEAK) ' <<<"$lines"; then return 1; fi
  return 0
}

# cargo_test's nextest arm: one `cargo nextest run` over the binaries that
# are not cached, chosen by their nextest binary ids, which
# `cargo nextest list` maps from their paths (a path without an id is a red
# row, never a binary left out). Reads cargo_test's locals; $1 is the log
# directory. Each binary gets the nextest result lines that name it as its log
# (`  PASS [ 0.010s] ( 1/17) <id> <test>`: a status word, then a bracketed
# time). Cargo's own lines in the same log, such as "Compiling <package> ..."
# when nextest rebuilds a crate whose build script reran, name the package too
# and are not results.
# A binary named by a result line other than PASS, SLOW, SKIP or LEAK failed;
# LEAK is a test that passed and left a process holding its output (nextest
# counts it passed: "2 passed (1 leaky)"). A binary no result line names
# failed too (nextest_verdict).
nextest_run() {
  local logs=$1 ids j id n expr="" st vrc
  ids=$(cargo nextest list "${cargo_args[@]}" --message-format json 2>/dev/null | python3 -c '
import json, sys
for k, v in json.load(sys.stdin)["rust-suites"].items():
    print(v["binary-path"] + "\t" + k)
') || { echo "cargo_test: cargo nextest list failed"; return 1; }
  local -A id_of=()
  while IFS=$'\t' read -r a id; do id_of[$a]=$id; done <<< "$ids"
  local -a run_ids=()
  for ((j = 1; j <= ${#exes[@]}; j++)); do
    [ "${states[j - 1]}" = run ] || continue
    id=${id_of[${exes[j - 1]}]-}
    [ -n "$id" ] || { echo "cargo_test: nextest has no binary id for ${exes[j - 1]}"; return 1; }
    run_ids[j]=$id
    expr="${expr:+$expr | }binary_id(=$id)"
  done
  # The tests nextest selects in each binary (not ignored, matching the filter).
  local -A selected=()
  local counts
  counts=$(cargo nextest list "${cargo_args[@]}" "${filter[@]}" -E "$expr" --message-format json 2>/dev/null | python3 -c '
import json, sys
for k, v in json.load(sys.stdin)["rust-suites"].items():
    n = sum(1 for t in v["testcases"].values() if not t["ignored"] and t["filter-match"]["status"] == "matches")
    print(k + "\t" + str(n))
' ; exit "${PIPESTATUS[0]}") || { echo "cargo_test: cargo nextest list of the selected binaries failed"; return 1; }
  while IFS=$'\t' read -r id n; do selected[$id]=$n; done <<< "$counts"
  # Binaries whose every test is #[ignore]d (tests/v3d_glmark2_words.rs needs a
  # corpus) select none, and a run of only such binaries is no failure, as it
  # is none under libtest: each one's log says "no tests selected". A name
  # filter that selects nothing stays nextest's error.
  local -a none=()
  [ "${#filter[@]}" -gt 0 ] || none=(--no-tests=pass)
  cargo nextest run "${cargo_args[@]}" --no-fail-fast --test-threads "$TEST_JOBS" "${none[@]}" "${filter[@]}" \
    -E "$expr" > "$logs/nextest.log" 2>&1
  st=$?
  local named=0
  for j in "${!run_ids[@]}"; do
    nextest_verdict "$logs/nextest.log" "${run_ids[j]}" "${selected[${run_ids[j]}]-x}" > "$logs/$j.log"
    vrc=$?
    echo "$vrc" > "$logs/$j.rc"
    [ "$vrc" -ne 0 ] && named=$((named + 1))
  done
  if [ "$st" -ne 0 ]; then
    # Nothing from a failed run is recorded. A failed run that names no
    # binary fails them all.
    : > "$logs/norecord"
    if [ "$named" -eq 0 ]; then
      for j in "${!run_ids[@]}"; do echo "$st" > "$logs/$j.rc"; done
    fi
  fi
  return 0
}
