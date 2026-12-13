#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The path-to-scope map check.sh --changed selects rows by, the selection of
# the rows that declare their reads, and the plans of a docs, a V3D, a
# gl_test and a shared-layer change. It starts about 16
# check.sh plans at once (its first `wait`), so it weighs 16 cores in the
# pool (as many as the pool has, if fewer).
# gate-row: row: tools   check.sh --changed: the path-to-scope map and four plans
# gate-row: scope: local
# gate-row: run: tools/check_scope_selftest.sh
# gate-row: weight: 16
# gate-row: reads: **/*.rs **/*.sh **/*.py **/check.rows **/Cargo.toml Cargo.lock tools/**
#
# Checks how tools/check.sh --changed selects rows. A path that lands in the
# wrong scope skips the rows that would have caught its break.
#
# Nothing here is a copy of the map or a list of the tree's rows, so a new
# row, test file or path edits nothing here (issue #25328). What it checks:
# - the rules of the map that do not depend on the tree's rows: a shared
#   layer and an unknown path reach every row, a new tool and its self-test
#   the tools scope, a document no scoped row, a test file the tests scope;
# - that a row that declares its reads (a script row) is planned exactly
#   when its globs match a changed path (tools/check_reads.py reached);
# - for every row of the full plan, that a change of each file it names (a
#   test target it runs, a path in its label) plans it
#   (tools/check_row_reach.py, from YAKOGL_CHECK_PLAN=reach), and that each
#   scope it names is one some tracked path selects;
# - that the answer of tools/check_row_reach.py is check.sh's own plan for a
#   few paths of each kind;
# - how the plan of a change is made: --no-clippy, --local, gaps, narrowed
#   configurations, the tier tables, the images of a board's files.
set -u
cd "$(dirname "$0")/.." || exit 2
# The plans below pin the default CONFIGS. The gate runs this selftest with
# its own environment, so a narrowed YAKOGL_CHECK_CONFIGS would otherwise
# change every plan here (the narrowed plan below sets it itself).
unset YAKOGL_CHECK_CONFIGS
# The same for MESA_V3D_TREE: with a built Mesa tree, check.sh plans three V3D
# Mesa rows instead of four (no "build v3d mesa reference"), so every plan
# below would lose that row on a host that sets it.
unset MESA_V3D_TREE
# And MESA_PAN_TREE: the pan_shc row is a gap without it and a plan row with
# it; the plans below are made without it.
unset MESA_PAN_TREE
# And DEQP_GLES3_TEST_DIR: without the corpus the shaderc rows carry a gap
# naming it; the plans below are made without it.
unset DEQP_GLES3_TEST_DIR
# check.sh fills an unset input from the dependency layout (tools/cts/deps.toml),
# which would bring every variable above back on a host that has one: the plans
# are made with no layout (a directory that does not exist).
export CONNECTED_DEPS_DIR=$PWD/build/check/no-layout
fails=0
checks=0
# want <path> <scopes>: a rule of the map, by one path it covers. The paths
# are collected and asked in one `tools/check.sh --scope-of` at the end
# (check_wants): each start of check.sh costs time.
want_paths=()
want_scopes=()
want() {
  want_paths+=("$1")
  want_scopes+=("$2")
}
check_wants() {
  local got i line
  got=$(tools/check.sh --scope-of "${want_paths[@]}")
  for i in "${!want_paths[@]}"; do
    checks=$((checks + 1))
    # the line of this path: its first word, not a longer path that ends with it
    line=$(awk -v p="${want_paths[$i]}" '$1 == p { print; exit }' <<<"$got")
    if [ "${line#"${want_paths[$i]} "}" != "${want_scopes[$i]}" ]; then
      echo "FAIL ${want_paths[$i]}: scope '${line#"${want_paths[$i]} "}', expected '${want_scopes[$i]}'"
      fails=$((fails + 1))
    fi
  done
}
# shared layers and the unknown select every row
want src/gl/draw.rs all
want src/gl/lib.rs all
want src/gl/hooks.rs all
want src/gl/testutil.rs all
want src/gl/build.rs all
want src/gl/Cargo.toml all
want src/lib.rs all
want src/core/util.rs all
want src/core/backend.rs all
want src/core/gpu/mod.rs all
want src/core/gpu/mali.rs all
want src/backend.h all
want src/osal/zephyr.c all
want src/shaderc/online/sema.rs all
want src/shaderc/online/mod.rs all
want src/shaderc/lib.rs all
want src/shaderc/build.rs all
want src/shaderc/mesa_reference_cfg.rs all
want src/shaderc/Cargo.toml all
want capi/assemble.cmake all
want Cargo.toml all
want tools/check.sh all
want tools/land.sh all
want tools/gate/lib.sh all
want tools/gate/cargo.sh all
# a new tool and its self-test reach the tools rows (tools/check.rows'
# last claim; a self-test's own row is one of them): a recorded row of
# another scope that reads the tool is reached by the reads record
want tools/some_new_tool_selftest.sh tools
want tools/some-new-tool-selftest.sh tools
want tools/check_pool_selftest.sh tools
want tools/newdir/selftest.sh tools
want tools/some_new_tool.sh tools
want tools/selftest_helper.sh tools
# it decides which test targets the whole-suite rows build
want tools/check_live_tests.py all
want tools/check_live_tests_selftest.py tools
want third_party/mesa-26.2.1/src/broadcom/cle/v3d_packet.xml all
want some/new/place.rs all
# it decides which rows the test files declare and what a path reaches
want tools/check_rows.py all
# a claim decides what the paths under it reach
want tests/check.rows all
# they decide which rows a change reaches by what the rows read
want tools/check_reads.py all
want tools/reads/rowtrace.c all
# paths narrowed from `all` to the rows that read them (docs/ci.md, "Narrowed
# scopes"): scripts only the tools self-tests read, the licence allowlist, and
# the release tools' list and fixtures (the licence audit and the redaction
# scan read them: their reads reach them)
want tools/mp2s_session.sh tools
want tools/mp2_qemu_check.sh tools
want tools/board-session-lib.sh all
want tools/imx95_bbm_record.sh tools
want tools/license_audit.allow tools
want tools/release/snapshot-exclude tools
want tools/release/testdata/redaction-scan/deqp-version.txt tools
want check.rows all
# a document reaches no scoped row: the rows that read documents are script
# rows, and their reads name the documents (issue #25243)
want docs/standalone-boot.md docs
want website/index.html docs
want tools/mali/README.md docs
# the plan for a given change (YAKOGL_CHECK_PATHS stands in for the diff)
# A stand-in west workspace, so the image rows are planned rather than gaps
# (plan mode runs nothing, so the directory only has to exist).
# The same for the glmark2 tree (the corpus row needs GLMARK2_SRC/src).
# MESA_V3D_TREE is emptied (PLAN_V3D_TREE overrides it): set, it replaces the v3d Mesa reference build row
# with nothing, so the plan's rows would depend on the host.
mkdir -p build/check/plan-ws/zephyr build/check/plan-gm2/src build/check/plan-notmesa
# real_plan <paths>: check.sh's own plan of a change of <paths>.
real_plan() {
  ZEPHYR_WS=$PWD/build/check/plan-ws GLMARK2_SRC=$PWD/build/check/plan-gm2 MESA_V3D_TREE=${PLAN_V3D_TREE:-} \
    YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS="$1" tools/check.sh --changed HEAD 2>&1 |
    sed 's/\x1b\[[0-9;]*m//g'
}
local_plan() {
  ZEPHYR_WS=$PWD/build/check/plan-ws YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS="$1" tools/check.sh --local HEAD 2>&1 |
    sed 's/\x1b\[[0-9;]*m//g'
}
# Each start of check.sh costs seconds, so it is started only for what one
# listing cannot answer, and those starts run at once: the listing of every
# row with what reaches it (YAKOGL_CHECK_PLAN=reach), and the plans that
# depend on an option, the environment or the runner's own row (the tier
# tables). Every other plan below comes from the listing through
# tools/check_row_reach.py, which the last checks compare with check.sh's
# own plans of this list.
# --only <ERE> (checked below with the --no-clippy plan): a row matches, and
# with no ZEPHYR_WS the images' gap, which stands for the zephyr rows
only_re='^run +v3d job_check |^zephyr '
pl=$(mktemp -d "${TMPDIR:-/tmp}/check_scope_selftest.XXXXXX") || exit 2
trap 'rm -rf "$pl"' EXIT
ZEPHYR_WS=$PWD/build/check/plan-ws GLMARK2_SRC=$PWD/build/check/plan-gm2 MESA_V3D_TREE= \
  YAKOGL_CHECK_PLAN=reach tools/check.sh > "$pl/listing" 2>&1 &
real_plan docs/standalone-boot.md > "$pl/docs" &
real_plan src/gl/draw.rs > "$pl/full" &
# every row: a run without --changed
ZEPHYR_WS=$PWD/build/check/plan-ws GLMARK2_SRC=$PWD/build/check/plan-gm2 MESA_V3D_TREE= \
  YAKOGL_CHECK_PLAN=1 tools/check.sh 2>&1 | sed 's/\x1b\[[0-9;]*m//g' > "$pl/every" &
real_plan tests/es3_tf_api.rs > "$pl/tests" &
real_plan src/v3d/job.rs > "$pl/v3d" &
real_plan tools/mali/pan_shc.c > "$pl/pan_shc" &
real_plan driver/boards/st/stm32mp257f_dk/board.yml > "$pl/board" &
PLAN_V3D_TREE=$PWD/build/check/plan-notmesa real_plan driver/src/v3d/v3d_cl.h > "$pl/notmesa" &
YAKOGL_CHECK_CONFIGS="host-test,gpu-powervr" real_plan src/pvr/draw.rs > "$pl/narrowed" &
ZEPHYR_WS=$PWD/build/check/plan-ws GLMARK2_SRC=$PWD/build/check/plan-gm2 MESA_V3D_TREE= \
  YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS="src/v3d/job.rs driver/src/v3d/v3d_cl.h" tools/check.sh --no-clippy --changed HEAD > "$pl/noclippy" 2>&1 &
env -u ZEPHYR_WS GLMARK2_SRC=$PWD/build/check/plan-gm2 MESA_V3D_TREE= \
  YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS="src/v3d/job.rs driver/src/v3d/v3d_cl.h" tools/check.sh --no-clippy --only "$only_re" --changed HEAD > "$pl/only" 2>&1 &
env -u ZEPHYR_WS YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS=tools/probes/stm32mp257f_dk/mp2_hello/src/main.c \
  tools/check.sh --changed HEAD > "$pl/nozephyr" 2>&1 &
local_plan src/gl/draw.rs > "$pl/local" &
local_plan src/v3d/job.rs > "$pl/local_v3d" &
# every row's readers, as tools/check_scope_readers.py finds them, with the
# listing's environment (its rows are the listing's): the c35b3702 case below
ZEPHYR_WS=$PWD/build/check/plan-ws GLMARK2_SRC=$PWD/build/check/plan-gm2 MESA_V3D_TREE= \
  python3 -I tools/check_scope_readers.py --list > "$pl/readers" 2>&1 &
# A change of tools/check.sh runs the rows whose definition it changed
# (rows_changed_by_script). YAKOGL_CHECK_BASE_SCRIPT stands in for the merge
# base's script: this script with one edit, so each case is the change from
# that edit back to this script. Each case has its own base file, and the
# cases run at once with the plans above (each lists the row definitions of
# two scripts); the checks of each case are further below.
mkdir "$pl/base" || exit 2
# script_case <case> <python expression of s> [<paths>]: the plan of a change
# of <paths> (tools/check.sh when none) whose merge base's script is this
# script edited by the expression, into $pl/script.<case>. s is the script
# with the text of each of its parts (tools/gate/<part>.sh) in the place of
# the line that loads it: the base is one file, and the gate reads its own
# definitions the same way (gate_script_text), so a case can edit any part.
script_case() {
  local base=$pl/base/$1.sh
  if ! python3 -c 'import re, sys; s = re.sub(r"(?m)^gate_file=(tools/gate/[a-z_]+\.sh); eval \"\$GATE_PART\"\n", lambda m: open(m.group(1)).read(), open("tools/check.sh").read()); t = eval(sys.argv[1]); assert t != s or sys.argv[1] == "s", "the edit changed nothing"; open(sys.argv[2], "w").write(t)' "$2" "$base"; then
    echo "FAIL script, $1: the edit of the base does not apply"
    fails=$((fails + 1))
    return
  fi
  YAKOGL_CHECK_BASE_SCRIPT=$base ZEPHYR_WS=$PWD/build/check/plan-ws GLMARK2_SRC=$PWD/build/check/plan-gm2 \
    MESA_V3D_TREE= YAKOGL_CHECK_PLAN=1 YAKOGL_CHECK_PATHS="${3:-tools/check.sh}" tools/check.sh --changed HEAD \
    > "$pl/script.$1" 2>&1 &
}
# a function rows call (knobs_file_tests)
script_case wrapper 's.replace("""  printf \x27%s\\n\x27 "$out" | tests_as_declared "tests/$1.rs"\n""", """  printf \x27%s\\n\x27 "$out" | tests_as_declared "tests/$1.rs" || return 1\n""")'
# a function a function of the rows calls (nextest_verdict, through cargo_test)
script_case called 's.replace("""    echo "no tests selected in $2"\n""", """    echo "no test selected in $2"\n""")'
# a variable only a function of the row reads
script_case variable 's.replace("KNOB_VIVANTE_SYMBOLS=\"gc_debug_chain_open_kick ", "KNOB_VIVANTE_SYMBOLS=\"gc_debug_x gc_debug_chain_open_kick ", 1)'
# the machinery, three parts in one base (the reason names each part): a
# function no row calls (run_row), a statement of the set-up, a statement
# below the rows line that changes the shell
script_case machinery 's.replace("  export ROW_SEQ=$n", "  export ROW_SEQ=$n ROW_X=1", 1).replace("JOBS=${YAKOGL_CHECK_JOBS:-1}\n", "JOBS=${YAKOGL_CHECK_JOBS:-1}\nJOBS_X=1\n", 1).replace("# ==== the rows ====\n", "# ==== the rows ====\numask 0022\n", 1)'
# a comment of the set-up: the script is the same in every row definition
script_case comment 's.replace("JOBS=${YAKOGL_CHECK_JOBS:-1}\n", "# a comment\nJOBS=${YAKOGL_CHECK_JOBS:-1}\n", 1)'
# the text of a part (tools/gate/scope.sh), the part as the only changed
# path: a comment of it, and a function of it no row calls
script_case part_comment 's.replace("path_scopes() {\n", "# a comment\npath_scopes() {\n", 1)' tools/gate/scope.sh
script_case part_machinery 's.replace("path_scopes() {\n", "path_scopes() {\n  :\n", 1)' tools/gate/scope.sh
# a merge base from before the rule
script_case old_base '"#!/bin/bash\necho an old gate\n"'
# A planned reader of a lane whose writer the plan leaves out: --only keeps
# the api coverage row alone, and it reads the archive of the yakogl-capi
# build, which --only leaves out
ZEPHYR_WS=$PWD/build/check/plan-ws GLMARK2_SRC=$PWD/build/check/plan-gm2 MESA_V3D_TREE= YAKOGL_CHECK_PLAN=1 \
  YAKOGL_CHECK_PATHS=tools/api_coverage.py tools/check.sh --only '^tools +api coverage: gl2' --changed HEAD \
  > "$pl/lane_pull" 2>&1 &
# A change of a check.rows file (rows_changed_by_script, claim_changes): the
# merge base is this work tree with one check.rows file edited, made as a
# commit in an object directory of its own (the repository's objects are
# its alternates, so nothing is written into them), and the change is the
# edit undone. The file and the path are chosen from the tree: the first
# claim of a whole directory whose scopes are neither every row nor the
# PowerVR's (the heavy row below), and a tracked file in that directory.
objs=$pl/objects
mkdir -p "$objs" || exit 2
git_objs=(GIT_OBJECT_DIRECTORY="$objs" GIT_ALTERNATE_OBJECT_DIRECTORIES="$(git rev-parse --path-format=absolute --git-path objects)")
cp "$(git rev-parse --git-path index)" "$pl/index" &&
  env "${git_objs[@]}" GIT_INDEX_FILE="$pl/index" git add -u &&
  work_tree_tree=$(env "${git_objs[@]}" GIT_INDEX_FILE="$pl/index" git write-tree) || exit 2
claim_line=$(python3 -I tools/check_rows.py --claims | awk -F'\t' '$2 == "*" && $3 !~ /(^| )(all|pvr)( |$)/ { print; exit }')
claim_dir=${claim_line%%$'\t'*}
claim_file=$claim_dir/check.rows
claim_path=$(git ls-files -- "$claim_dir" | grep -vx "$claim_file" | head -1)
# rows_case <case> <file> <python expression of s, the text of <file>>
# [<paths>]: the plan of a change of <file> (of <paths> when given) from a
# base where <file> is the expression
rows_case() {
  local blob tree commit file=$2
  blob=$(python3 -c 'import sys; s = open(sys.argv[2]).read(); t = eval(sys.argv[1]); assert t != s, "the edit changed nothing"; sys.stdout.write(t)' "$3" "$file" |
    env "${git_objs[@]}" git hash-object -w --stdin) &&
    tree=$(cp "$pl/index" "$pl/index.$1" && env "${git_objs[@]}" GIT_INDEX_FILE="$pl/index.$1" sh -c \
      'git read-tree "$1" && git update-index --cacheinfo "100644,$2,$3" && git write-tree' - "$work_tree_tree" "$blob" "$file") &&
    commit=$(env "${git_objs[@]}" GIT_AUTHOR_NAME=selftest GIT_AUTHOR_EMAIL=selftest@invalid GIT_COMMITTER_NAME=selftest \
      GIT_COMMITTER_EMAIL=selftest@invalid git commit-tree "$tree" -m "rows case $1") || {
    echo "FAIL rows, $1: the base commit was not made"
    fails=$((fails + 1))
    return
  }
  env "${git_objs[@]}" YAKOGL_CHECK_BASE_SCRIPT=tools/check.sh YAKOGL_CHECK_BASE_ROWS_AT="$commit" \
    ZEPHYR_WS=$PWD/build/check/plan-ws GLMARK2_SRC=$PWD/build/check/plan-gm2 MESA_V3D_TREE= YAKOGL_CHECK_PLAN=1 \
    YAKOGL_CHECK_PATHS="${4:-$file}" tools/check.sh --changed HEAD > "$pl/rows.$1" 2>&1 &
}
# the base had one more claim, of the path, under a scope of its own (the
# change removed it): the path reaches its scopes of then and of now
rows_case claim_removed "$claim_file" "\"paths: ${claim_path#"$claim_dir"/}\\nscope: selftestprobe\\n\\n\" + s"
# a base the collector refuses: every row
rows_case refused "$claim_file" 's + "\nscope: Refused\n"'
# the first row a check.rows file declares, with another command in the base
# (the change gave it its command): that row runs, and no other row of its
# directory's claim
# (a row of a check.rows file: a script's header rows are edited with the
# script, which reaches them by its own scopes)
IFS=$'\x1f' read -r -a first_block < <(python3 -I tools/check_rows.py --blocks |
  awk -F'\x1f' '$1 == "row" && $2 ~ /(^|\/)check\.rows$/ { print; exit }')
ROWS_LABEL=${first_block[2]} rows_case row_changed "${first_block[1]}" \
  's.replace("\nrow: %s\nrun: " % __import__("os").environ["ROWS_LABEL"], "\nrow: %s\nrun: true || " % __import__("os").environ["ROWS_LABEL"], 1)'
# a row the base did not have (its block, from its `row:` line on)
rows_case new_row check.rows '__import__("re").sub(r"\nrow: no Mesa reference in the artefact\n(?:[^\n]+\n)*", "\n", s, count=1)'
# a part of the script in the base commit, which the base's script loads
# from that commit: a comment of it, and a function of it no row calls
rows_case part_comment tools/gate/scope.sh 's.replace("path_scopes() {\n", "# a comment\npath_scopes() {\n", 1)'
rows_case part_machinery tools/gate/scope.sh 's.replace("path_scopes() {\n", "path_scopes() {\n  :\n", 1)'
# a row's command, with another path
rows_case command check.rows 's.replace("run: check_table_absent\n", "run: check_table_absent x\n", 1)' "check.rows src/mali/x.rs"
# the engine (a statement of the set-up) and that check.rows file in one diff
script_case machinery_rows 's.replace("JOBS=${YAKOGL_CHECK_JOBS:-1}\n", "JOBS=${YAKOGL_CHECK_JOBS:-1}\nJOBS_X=1\n", 1)' \
  "tools/check.sh ${first_block[1]}"
wait
for f in "$pl"/*; do [ -f "$f" ] && sed -i 's/\x1b\[[0-9;]*m//g' "$f"; done
# The path sets of the plans below that come from the listing. They are
# made in one run of tools/check_row_reach.py (each of its runs starts
# check.sh once, for the paths' scopes); a plan of a set not listed here is
# made on its own when asked, which only costs time.
stm32_paths=(driver/boards/st/stm32mp257f_dk/board.yml driver/soc/st/stm32mp2x_a35/soc.yml
  driver/zephyr/lib/board/stm32mp2/stm32mp2_wdog.c tools/probes/stm32mp257f_dk/mp2_gpu/src/main.c)
rpi_zero_paths=(driver/boards/raspberrypi/rpi_zero_2w/rpi_zero_2w.dts driver/UPSTREAM.zephyr-rpi_zero_2w)
treekey_paths=(tests/treekey_probe.rs tests/mali_treekey_probe.rs src/pvr/draw.rs driver/rust/src/treekey_probe.rs
  tools/check_tree_key_scan.py docs/notes/x.md tools/cts/fault-record.py)
plan_sets=(docs/standalone-boot.md tools/cts/fault-record.py docs/es3-cts-failures.md
  tools/cts/log/2026-11-15-t6-gles2-S1-37305608/results.tsv src/v3d/job.rs src/mali/genxml/pack.rs
  tools/hostharness/glmark2/run.sh tools/mali/pan_shc.c driver/zephyr/lib/board/nanopc_t6/nanopc_t6.c
  "${stm32_paths[@]}" tools/vivante/gate_st.sh tools/probes/rpi_5/rpi5_hello/src/main.c
  tools/probes/verdin_imx95/imx95_scmi/src/main.c driver/samples/zephyr/glmark2/CMakeLists.txt
  driver/zephyr/lib/board/rpi5/rpi_wdog.c "${rpi_zero_paths[@]}" tools/v3d/shim71/clear.clif src/pvr/draw.rs
  driver/samples/zephyr/glmark2/src/gm_perf_page.h
  tools/yakogl-tools/src/recordcmd.rs driver/tools/pvrlab/gl_test.c "src/gl/draw.rs docs/x.md"
  tools/mali/panthor/src/dev.rs tests/es3_srgb.rs tests/common/mod.rs "tests/es3_tf_api.rs src/gl/draw.rs"
  tests/fixtures/v3d_texref.txt "${treekey_paths[@]}" src/gl/draw.rs
  tests/es3_tf_api.rs tests/es3_pvr_modf.rs driver/boards/st/stm32mp257f_dk/board.yml driver/src/v3d/v3d_cl.h)
mkdir "$pl/reach" || exit 2
python3 -I tools/check_row_reach.py --plans "$pl/reach" "${plan_sets[@]}" < "$pl/listing"
# plan <paths>: the plan of a change of <paths>, from the listing
plan() {
  local i
  for i in "${!plan_sets[@]}"; do
    [ "${plan_sets[$i]}" = "$1" ] && [ -f "$pl/reach/$((i + 1))" ] && { cat "$pl/reach/$((i + 1))"; return; }
  done
  # shellcheck disable=SC2086  # the paths are words
  python3 -I tools/check_row_reach.py --plan $1 < "$pl/listing"
}
expect() {
  local label=$1 pattern=$2 out=$3
  checks=$((checks + 1))
  grep -qE "$pattern" <<<"$out" || { echo "FAIL $label: no line matches '$pattern'"; fails=$((fails + 1)); }
}
# same <label> <want lines> <got lines>: the two sets of lines are equal; a
# failure names each line one side lacks. The checks below compare rows by
# name, not by a count: a row added anywhere edits no number here.
same() {
  local label=$1 d
  checks=$((checks + 1))
  d=$(diff <(printf '%s\n' "$2" | grep . | sort) <(printf '%s\n' "$3" | grep . | sort) | grep '^[<>]')
  [ -z "$d" ] || {
    echo "FAIL $label:"
    printf '%s\n' "$d" | sed 's/^< /  missing: /; s/^> /  extra:   /'
    fails=$((fails + 1))
  }
}
# rows <kinds> <plan output>: the names of the rows printed as one of <kinds>
rows() { printf '%s\n' "$2" | grep -E "^($1) " | cut -c7-; }
# readers [<paths>]: the rows of the listing that declare their reads (their
# label, or a gap's text, then the unit separator and the globs); with
# <paths>, the names of those whose globs match one of the paths, as
# check.sh asks tools/check_reads.py
readers() {
  grep -E $'^(plan|gap) .*\t.*; globs .' "$pl/listing" | cut -c7- | sed $'s/\treach .*; globs /\x1f/' |
    if [ $# -eq 0 ]; then cut -d$'\x1f' -f1; else
      # shellcheck disable=SC2086  # the paths are words
      python3 -I tools/check_reads.py reached $1
    fi
}
# by_reads <label> <paths> <plan output>: the rows that declare their reads
# are planned (or gaps) exactly when their globs match one of the paths: no
# reader of a path is left out, and no other is planned (but a lane's
# writer, which a planned reader of the lane brings along)
by_reads() {
  local want got extra lane_w tables='^gen     precompiled tables for the tier configurations$'
  # (the tier tables are the runner's: planned before their first reader)
  want=$(readers "$2" | grep -vE "$tables" | sort -u)
  got=$(comm -12 <(rows 'plan|gap' "$3" | sed -E 's/ +\[[0-9?]+s\]$//' | grep -vE "$tables" | sort -u) <(readers | sort -u))
  same "$1: the rows that read it" "$want" "$(comm -12 <(printf '%s\n' "$want") <(printf '%s\n' "$got"))"
  lane_w=$(grep -E $'^(plan|gap) .*\t.*; uses[^;]* w:' "$pl/listing" | cut -c7- | cut -f1 | sort -u)
  extra=$(comm -13 <(printf '%s\n' "$want") <(printf '%s\n' "$got") | comm -23 - <(printf '%s\n' "$lane_w"))
  same "$1: no row that does not read it" "" "$extra"
}
out=$(plan docs/standalone-boot.md)
docs_plan=$out
expect "docs: the summary" '^check.sh: [0-9]+ ok, 0 failed, [0-9]+ gap\(s\).*skipped \(--changed HEAD, scopes: docs \)' "$out"
# A docs change reaches the rows every change reaches (scope all) and the
# rows that read the document (their reads), and no other.
by_reads "docs" docs/standalone-boot.md "$out"
# scoped_rows <scope>...: the rows of the full listing (plan or gap) that one
# of the scopes reaches
scoped_rows() {
  awk -F'\t' -v want=" $* " '/^(plan|gap) / {
    s = $2; sub(/^reach /, "", s); sub(/;.*/, "", s); n = split(s, w, " ")
    for (i = 1; i <= n; i++) if (index(want, " " w[i] " ")) { print substr($1, 7); break } }' "$pl/listing"
}
# planned <label> <rows> <plan output>: each of <rows> is planned (or a gap)
planned() {
  local miss
  checks=$((checks + 1))
  miss=$(comm -23 <(printf '%s\n' "$2" | grep . | sort -u) <(rows 'plan|gap' "$3" | sort -u))
  [ -z "$miss" ] || { echo "FAIL $1:"; printf '%s\n' "$miss" | sed 's/^/  not planned: /'; fails=$((fails + 1)); }
}
# every row the all scope reaches
planned "docs: every row of the all scope" "$(scoped_rows all)" "$out"
expect "docs: no Mali row" '^skip  clippy  host-test,gpu-mali,shaderc-online,no-shader-table$' "$out"
want docs/es3-cts-failures.md docs
want docs/es3/host-gles3-tip.tsv docs
# c35b3702 changed docs/es3-cts-failures.md alone; the self-test that read
# the document was not in its plan, passed nowhere, and main was red after the
# merge. A change of the document plans every row that reads it: the rows
# whose reads name it, and every row the scope checker finds reading it today.
out=$(plan docs/es3-cts-failures.md)
by_reads "c35b3702" docs/es3-cts-failures.md "$out"
expect "c35b3702: the checker listed the readers" '^check_scope_readers: [0-9]+ row\(s\), ' "$(cat "$pl/readers")"
# (the checker prints a label with its runs of blanks made one)
checks=$((checks + 1))
miss=$(comm -23 <(sed -n 's/^reads: \(.*\) reads docs\/es3-cts-failures\.md (.*/\1/p' "$pl/readers" | sort -u) \
  <(rows 'plan|gap' "$out" | tr -s ' ' | sort -u))
[ -z "$miss" ] || {
  echo "FAIL c35b3702: every row that reads docs/es3-cts-failures.md:"
  printf '%s\n' "$miss" | sed 's/^/  not planned: /'
  fails=$((fails + 1))
}
out=$(plan tools/cts/log/2026-11-15-t6-gles2-S1-37305608/results.tsv)
expect "a slice file: the slice format check" "^plan  tools   tools/cts/slices-selftest.sh\$" "$out"
out=$(plan src/v3d/job.rs)
expect "v3d: its clippy row" '^plan  clippy  host-test,gpu-v3d,shaderc-online,no-shader-table$' "$out"
expect "v3d: its image" '^plan  zephyr  rpi4 ' "$out"
expect "v3d: no PowerVR row" '^skip  clippy  host-test,gpu-powervr$' "$out"
by_reads "v3d" src/v3d/job.rs "$out"
# the C packer the Mesa reference rows compare
expect "v3d: the Mesa reference" '^plan  run     v3d job_check' "$(plan driver/src/v3d/v3d_cl.h)"
# the gl_test images with the multisample overlay (rows of tools/check.rows):
# a change of gl_test.c, of the overlay or of src/gl reaches the three; a V3D
# change only the Pi 4's
for msaa_path in driver/tools/pvrlab/gl_test.c driver/samples/zephyr/gl_test/msaa-fbo.conf src/gl/blit.rs; do
  msaa_out=$(plan "$msaa_path")
  for msaa_board in am62p imx8mp rpi4; do
    expect "$msaa_path: the $msaa_board gl_test image with msaa-fbo.conf" "^(plan|gap)  zephyr  $msaa_board gl_test image with msaa-fbo.conf, -Werror" "$msaa_out"
  done
done
expect "v3d: the Pi 4's gl_test image with msaa-fbo.conf" '^(plan|gap)  zephyr  rpi4 gl_test image with msaa-fbo.conf, -Werror' "$out"
expect "v3d: no Mali row" '^skip  clippy  host-test,gpu-mali,shaderc-online,no-shader-table$' "$out"
# --no-clippy (a pull request's run): the same change plans no clippy row; each
# is counted as left to the nightly, never as a gap or a skip. Without the
# flag the clippy rows stay (the checks above).
out=$(cat "$pl/noclippy")
checks=$((checks + 1))
! grep -qE '^(plan|gap) +clippy' <<<"$out" || { echo "FAIL --no-clippy: a clippy row is planned"; fails=$((fails + 1)); }
expect "--no-clippy: the v3d clippy row is left out" '^left  clippy  host-test,gpu-v3d,shaderc-online,no-shader-table ' "$out"
expect "--no-clippy: its test row stays" '^plan  test +host-test,gpu-v3d' "$out"
expect "--no-clippy: counted apart" ', [1-9][0-9]* clippy rows left to the nightly,' "$out"
# --only <ERE>: of the same plan, the rows (and gaps) whose title matches
# stay; every other one is left out and counted apart, and the clippy rows
# are still --no-clippy's. Without --only (the plan above) nothing says so.
# (The --only run has no ZEPHYR_WS: its zephyr rows are the images' gap.)
nc_out=$(sed 's/\x1b\[[0-9;]*m//g' "$pl/noclippy")
out=$(sed 's/\x1b\[[0-9;]*m//g' "$pl/only")
same "--only: the matching rows stay" \
  "$(rows 'plan|gap' "$nc_out" | grep -E "$only_re" | grep -v '^zephyr ')" \
  "$(rows 'plan|gap' "$out" | grep -v '^zephyr ')"
expect "--only: a matching row runs" '^plan  run     v3d job_check ' "$out"
expect "--only: a matching gap stays a gap" '^gap   zephyr images: ' "$out"
only_left=$(rows left "$out" | grep ' (--only)$' | sed 's/ (--only)$//')
same "--only: every other row is left out" \
  "$(rows 'plan|gap' "$nc_out" | grep -vE "$only_re")" "$only_left"
expect "--only: the clippy rows stay --no-clippy's" '^left  clippy  .* \(clippy: left to the nightly\)$' "$out"
expect "--only: counted apart" \
  ", $(printf '%s\n' "$only_left" | grep -c .) rows left out by --only '\\^run \+v3d" "$out"
checks=$((checks + 1))
! grep -qE ' \(--only\)$|left out by --only' <<<"$nc_out" ||
  { echo "FAIL without --only: a line names --only"; fails=$((fails + 1)); }
# A MESA_V3D_TREE that is not a Mesa tree (no build-v3d) is a missing input:
# one gap naming it, not three failing rows.
out=$(cat "$pl/notmesa")
expect "v3d: a MESA_V3D_TREE without build-v3d is a gap" "^gap   v3d tex_check, cl_golden, job_check: MESA_V3D_TREE='.*plan-notmesa' has no build-v3d" "$out"
out=$(plan src/mali/genxml/pack.rs)
expect "mali: its clippy row" '^plan  clippy  host-test,gpu-mali,shaderc-online,no-shader-table$' "$out"
expect "mali: its tests" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table \(--lib mali' "$out"
mali_lib='^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table \(--lib, every test but the mali:: ones, failures as tools/mali/known-failures.txt\)$'
expect "mali: the rest of the library" "$mali_lib" "$out"
mali_all='^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table \(every tests/ target, failures as tools/mali/known-failures.txt\)$'
mali_all_es2='^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table,report-es2 \(every tests/ target, failures as tools/mali/known-failures.txt\)$'
expect "mali: every tests/ target" "$mali_all" "$out"
expect "mali: every tests/ target, report-es2" "$mali_all_es2" "$out"
expect "mali: the generated packers" '^plan  gen     src/mali/genxml == tools/mali/gen_pack_rs.py' "$out"
by_reads "mali genxml" src/mali/genxml/pack.rs "$out"
expect "mali: no V3D row" '^skip  clippy  host-test,gpu-v3d,shaderc-online,no-shader-table$' "$out"
# the shader NIR path's product test: its feature's rows (the test rows are
# declared in tests/mali_shader_nir.rs and tests/mali_locals.rs)
out=$(plan tests/mali_shader_nir.rs)
expect "mali: the shader NIR path's test row" '^plan  test    host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir \(tests/mali_shader_nir\.rs\)$' "$out"
expect "mali: the shader NIR path's clippy row" '^plan  clippy  host-test,gpu-mali,shaderc-online,no-shader-table,mali-shader-nir$' "$out"
# A harness script runs in the row that calls it: tools/hostharness/glmark2/run.sh
# is run by the glmark2 corpus row (a change there once passed a gate that
# skipped the only row able to fail on it).
out=$(plan tools/hostharness/glmark2/run.sh)
expect "hostharness: the glmark2 corpus row" '^plan  test    glmark2 corpus generated from GLMARK2_SRC' "$out"
expect "hostharness: not every row" '^check.sh: .*\(--changed HEAD, scopes: tools \)' "$out"
# a row that is a gap (its gap-unless fails) is reached by its reads too
out=$(plan tools/mali/pan_shc.c)
expect "mali: the pan_shc row, a gap without MESA_PAN_TREE" '^gap   mali pan_shc on the tri pair, the blend references and blend_nir_rules.rs: no MESA_PAN_TREE' "$out"
expect "mali: the snir fold vectors row, a gap without MESA_PAN_TREE" '^gap   mali snir fold vectors == nir_fold_vectors.sh: no MESA_PAN_TREE' "$out"
by_reads "mali pan_shc.c" tools/mali/pan_shc.c "$out"
expect "mali: not every row" '^check.sh: .*\(--changed HEAD, scopes: mali \)' "$out"
out=$(plan driver/zephyr/lib/board/nanopc_t6/nanopc_t6.c)
expect "nanopc_t6 glue: its image" '^plan  zephyr  nanopc_t6 t6_hello image' "$out"
expect "nanopc_t6 glue: the GPU sample's image" '^plan  zephyr  nanopc_t6 t6_gpu image' "$out"
expect "nanopc_t6 glue: the MMU probe's image" '^plan  zephyr  nanopc_t6 t6_mmu image' "$out"
expect "nanopc_t6 glue: the display adopt probe's image" '^plan  zephyr  nanopc_t6 t6_display image \(D2' "$out"
expect "nanopc_t6 glue: the cold display probe's image" '^plan  zephyr  nanopc_t6 t6_cold image \(D8' "$out"
# Z3's probe (on a run, a gap naming the firmware without it, as the row below)
expect "nanopc_t6 glue: the firmware probe's image" '^plan  zephyr  nanopc_t6 t6_fw image' "$out"
expect "nanopc_t6 glue: the submit probe's image" '^plan  zephyr  nanopc_t6 t6_submit image \(Z4\)' "$out"
expect "nanopc_t6 glue: the drivers crate tests" '^plan  test    yakogl-drivers' "$out"
# the Mali firmware row (a plan row here; on a run, `needs` makes it a gap
# naming the file where MALI_CSFFW or deps-env.sh's place has none)
expect "nanopc_t6 glue: the firmware row" '^plan  test    yakogl-drivers gpu::mali on the board.s mali_csffw.bin' "$out"
# the STM32MP257F-DK: each of its board files plans the board's five image
# rows; a probe's source, its own image
for p in "${stm32_paths[@]}"; do
  out=$(plan "$p")
  case "$p" in
  tools/probes/*) imgs=("mp2_gpu image") ;;
  *) imgs=("mp2_hello image \(the return trial, the watchdog marker\)" "mp2_identify image" "mp2_gpu image"
    "gc_fence image" "gc_clear image") ;;
  esac
  for img in "${imgs[@]}"; do
    expect "stm32mp257f_dk $p: the $img row" "^plan  zephyr  stm32mp257f_dk $img" "$out"
  done
  by_reads "stm32mp257f_dk $p" "$p" "$out"
done
# without a west workspace its image rows are the zephyr rows' one gap, never a pass
out=$(cat "$pl/nozephyr")
expect "stm32mp257f_dk without ZEPHYR_WS: the zephyr images gap" "^gap   zephyr images: no west workspace at ZEPHYR_WS=''" "$out"
checks=$((checks + 1))
! grep -qE '^(plan|ok) +zephyr  stm32mp257f_dk' <<<"$out" ||
  { echo "FAIL stm32mp257f_dk without ZEPHYR_WS: an image row is planned"; fails=$((fails + 1)); }
# its GPU row's host check: the gate_st.sh self-test (no Mesa tree), planned
# on a change of the script; the script's hwdb and golden checks need
# MESA_ETNA_TREE, which no runner's layout has, so they are no rows
out=$(plan tools/vivante/gate_st.sh)
checks=$((checks + 1))
! grep -qE 'gate_st\.sh (hwdb|golden)' <<<"$out" ||
  { echo "FAIL gate_st: a row runs a check that needs MESA_ETNA_TREE"; fails=$((fails + 1)); }
expect "gate_st: the self-test row" '^plan  tools   tools/vivante/gate_st_selftest.sh$' "$out"
expect "gate_st: the Vivante scope only" '^check.sh: .*\(--changed HEAD, scopes: vivante \)' "$out"
out=$(plan tools/probes/rpi_5/rpi5_hello/src/main.c)
expect "rpi_5 probe: the probe images row" '^plan  zephyr  rpi_5 probe images' "$out"
expect "rpi_5 probe: the fdt_walk host row (or its dtc gap)" '^(plan  test    rpi_5 fdt_walk host test|gap   rpi_5 fdt_walk host test: dtc is not on PATH)' "$out"
out=$(plan tools/probes/verdin_imx95/imx95_scmi/src/main.c)
expect "verdin_imx95 probe: the probe images row" '^plan  zephyr  verdin_imx95 probe images' "$out"
# the glmark2 image for the Verdin iMX95 (panel on, built only): a change under
# its sample directory plans the row
out=$(plan driver/samples/zephyr/glmark2/CMakeLists.txt)
expect "verdin_imx95 glmark2 sample: the glmark2 iMX95 image row" '^plan  zephyr  verdin_imx95 glmark2 image' "$out"
out=$(plan driver/zephyr/lib/board/rpi5/rpi_wdog.c)
expect "board layer: the rpi_5 gl_test image row" '^plan  zephyr  rpi_5 gl_test image' "$out"
by_reads "board layer" driver/zephyr/lib/board/rpi5/rpi_wdog.c "$out"
# the Raspberry Pi Zero 2 W's carried files: the row that compares them with
# upstream's hashes, and the image row of the files its build reads
for p in "${rpi_zero_paths[@]}"; do
  out=$(plan "$p")
  expect "rpi_zero_2w $p: the upstream hash row" \
    '^plan  sha256  driver/ Zephyr files for rpi_zero_2w' "$out"
  by_reads "rpi_zero_2w $p" "$p" "$out"
done
expect "rpi_zero_2w: the image row" '^plan  zephyr  rpi_zero_2w hello_world image' "$(plan "${rpi_zero_paths[0]}")"
# The rows that read every tracked file (`reads: **`: the licence audit, the
# redaction scan) are reached by any added or changed path, whatever scope
# the path has (7bd8a8e94 added data under tools/v3d and no row that audits
# licences ran).
licence_rows=$(grep -E $'^(plan|gap) .*\t.*; globs (.* )?\*\*( |$)' "$pl/listing" | cut -c7- | cut -f1)
expect "the licence audit reads every file" '^tools   licence audit ' "$licence_rows"
for p in tools/v3d/shim71/clear.clif docs/standalone-boot.md src/pvr/draw.rs; do
  planned "whole-tree readers: a change of $p reaches them" "$licence_rows" "$(plan "$p")"
done
out=$(plan src/pvr/draw.rs)
expect "pvr: no firmware row" '^skip  test    yakogl-drivers gpu::mali on the board.s mali_csffw.bin' "$out"
# The two host rows (2026-10-27): a change of each file their input key
# names reaches the row (the own-files rule below; they were rows of nothing
# before, so a change that broke them stayed green), and no more.
out=$(plan driver/samples/zephyr/glmark2/src/gm_perf_page.h)
expect "host rows: a sample header does not reach the latch model" '^skip  host    imx8mp latch model' "$out"
out=$(plan tools/yakogl-tools/src/recordcmd.rs)
expect "host rows: the decoder's crate reaches the PERF page row" '^plan  host    glmark2 PERF page' "$out"
out=$(plan driver/tools/pvrlab/gl_test.c)
expect "gl_test: the three images" '^plan  zephyr  imx8mp ' "$out"
expect "gl_test: its cc arms" '^plan  cc      gl_test.c ' "$out"
expect "gl_test: the shader header" '^plan  gen     gl_test_shaders' "$out"
expect "gl_test: no host suite" '^skip  test    host-test,gpu-powervr$' "$out"
# a shared layer: every row that has a scope, and the rows that read it
out=$(plan "src/gl/draw.rs docs/x.md")
expect "a shared layer: every scope" '^check.sh: [0-9]+ ok, 0 failed, [0-9]+ gap\(s\).*skipped \(--changed HEAD, scopes: all\)' "$out"
expect "a shared layer: the path is named" '^      every row: src/gl/draw.rs$' "$out"
same "a shared layer: no row with a scope skipped" "" "$(comm -23 <(rows skip "$out" | sort -u) <(readers | sort -u))"
by_reads "a shared layer" "src/gl/draw.rs docs/x.md" "$out"
# The tier tables are made exactly when a selected row reads them (#127):
# with CONFIGS narrowed to a set without `precompiled-shaders`, the
# no-compiler rows (not CONFIGS rows) still run, so the table row is planned,
# once and before them.
line_of() { grep -nxF -m1 "$1" <<<"$2" | cut -d: -f1; }
order() {
  local label=$1 first=$2 second=$3 out=$4 a b
  checks=$((checks + 1))
  a=$(line_of "$first" "$out")
  b=$(line_of "$second" "$out")
  if [ -z "$a" ] || [ -z "$b" ] || [ "$a" -ge "$b" ]; then
    echo "FAIL $label: '$first' (line ${a:-absent}) is not before '$second' (line ${b:-absent})"
    fails=$((fails + 1))
  fi
}
count() {
  local label=$1 pattern=$2 want=$3 out=$4 got
  checks=$((checks + 1))
  got=$(printf '%s\n' "$out" | grep -cE "$pattern")
  [ "$got" -eq "$want" ] || { echo "FAIL $label: $got line(s) match '$pattern', expected $want"; fails=$((fails + 1)); }
}
gen='plan  gen     precompiled tables for the tier configurations'
nocomp='plan  clippy  host-test,gpu-powervr,precompiled-shaders,no-shader-table (no compiler; lib and its tests)'
out=$(plan tools/mali/panthor/src/dev.rs)
expect "mali: its clippy row" '^plan  clippy  yakogl-mali-panthor$' "$out"
expect "mali: its test row" '^plan  test    yakogl-mali-panthor$' "$out"
# the aarch64 clippy row is a plan row where the rustup target exists and
# a gap line where it does not; either way it is named (the board binary's
# link is a hand step, not a row)
count "mali: its aarch64 clippy row (a plan row or a gap)" '^(plan  |.*gap   )clippy +yakogl-mali-panthor \(aarch64-unknown-linux-gnu' 1 "$out"
expect "mali: no PowerVR row" '^skip  clippy  host-test,gpu-powervr$' "$out"
out=$(cat "$pl/narrowed")
expect "narrowed CONFIGS: the no-compiler rows" "^${nocomp//[()]/.}\$" "$out"
order "narrowed CONFIGS: the tables before their first reader" "$gen" "$nocomp" "$out"
count "narrowed CONFIGS: the table row once" "^plan  gen     precompiled tables for the tier" 1 "$out"
# the control: the full plan (a run without --changed) keeps its rows, the
# table row once, before the first CONFIGS row that reads the tables
out=$(cat "$pl/every")
# Every row is in it, as a plan row or a gap (a row whose tool this host
# lacks is a gap here and a plan row on the gate host): none is skipped, and
# its rows are the rows the docs plan above prints, planned or skipped. So a
# row that a selection drops instead of skipping, or that is printed only
# when its scope is selected, is named here.
same "full plan: no row skipped" "" "$(rows skip "$out")"
same "full plan: the rows of every plan" \
  "$(rows 'plan|gap|skip' "$(cat "$pl/docs")")" "$(rows 'plan|gap' "$out")"
count "full plan: the table row once" "^plan  gen     precompiled tables for the tier" 1 "$out"
order "full plan: the tables before their first reader" "$gen" \
  'plan  clippy  host-test,gpu-powervr,shaderc-online,precompiled-shaders' "$out"
# no reader selected, no table row (a docs change)
out=$(cat "$pl/docs")
count "docs: no table row" "^plan  gen     precompiled tables for the tier" 0 "$out"
# A change confined to tests/ (scope tests): the test rows of the targets it
# reaches, and what every change reaches; no image, driver, sample, aarch64,
# table or tool row (tools/check_tests_reach.py names the targets).
want tests/es3_tf_api.rs tests
want tests/common/mod.rs tests
want tests/usc_exec/mod.rs tests
want tests/fixtures/v3d_texref.txt tests
want tools/release/redaction-scan.allow tools
tests_plan=$(cat "$pl/tests")
expect "tests: the summary" 'scopes: tests' "$tests_plan"
expect "tests: the targets" '^check.sh: tests scope: targets .*es3_tf_api' "$tests_plan"
expect "tests: a PowerVR suite row" '^plan  test    host-test,gpu-powervr$' "$tests_plan"
expect "tests: a GC7000 suite row" '^plan  test    host-test,gpu-vivante$' "$tests_plan"
expect "tests: the source rules row (it reads tests/*.rs)" '^plan  tools   source rules: ' "$tests_plan"
expect "tests: the target's own row (V3D)" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_tf_api.rs\)$' "$tests_plan"
expect "tests: es3_pvr_modf selects its own PowerVR row" '^plan  test    host-test,gpu-powervr,shaderc-online \(tests/es3_pvr_modf.rs\)$' "$(plan tests/es3_pvr_modf.rs)"
expect "tests: es3_srgb selects its PowerVR row" '^plan  test    host-test,gpu-powervr,shaderc-online \(tests/es3_srgb.rs\)$' "$(plan tests/es3_srgb.rs)"
expect "tests: no other target's row" '^skip  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(tests/es3_srgb.rs\)$' "$tests_plan"
v3d_all='^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(every tests/ target\)$'
expect "tests: the whole-directory V3D row" "$v3d_all" "$tests_plan"
expect "tests: the whole-directory Mali row" "$mali_all" "$tests_plan"
expect "tests: the whole-directory Mali row, report-es2" "$mali_all_es2" "$tests_plan"
v3d_plan=$(plan src/v3d/job.rs)
expect "v3d: the whole-directory tests row" "$v3d_all" "$v3d_plan"
count "v3d: the whole-directory tests row, once" "$v3d_all" 1 "$v3d_plan"
expect "tests: fmt runs" '^plan  cargo fmt --check$' "$tests_plan"
planned "tests: the whole-tree readers" "$licence_rows" "$tests_plan"
by_reads "tests" tests/es3_tf_api.rs "$tests_plan"
# The rows with a scope a change confined to tests/ never plans: an image, a
# driver, cc, run or check row, a check.sh or board tool (a row that
# declares its reads runs when it reads the change, above). `+` after a
# kind, not a count of spaces: a label pads its kind to eight columns
# (`tools   check.sh ...`), and a pattern with one space too few matches no
# row at all.
not_for_tests='^plan +((zephyr|cc|run|check) |tools +(tools/)?(check|board)|clippy +yakogl-)'
checks=$((checks + 1))
if comm -23 <(rows plan "$tests_plan" | sed -E 's/ +\[[0-9?]+s\]$//' | sort -u) <(readers | sort -u) | sed 's/^/plan  /' |
  grep -qE "$not_for_tests"; then
  echo "FAIL tests: an image, driver, cc, run, check or tool row is planned"; fails=$((fails + 1))
fi
# a narrowed run builds the targets the change reaches and no other
expect "tests: one file, one target" '^check.sh: tests scope: targets es3_srgb$' "$(plan tests/es3_srgb.rs)"
# a shared module reaches the targets that use it, and a mix with src/ is every row
expect "tests: a shared module reaches its users" 'targets .*es3_gc_const_array' "$(plan tests/common/mod.rs)"
mix_plan=$(plan "tests/es3_tf_api.rs src/gl/draw.rs")
expect "tests: a tests/ and src/ mix is every row" 'scopes: all' "$mix_plan"
# The control of the check above: in a plan of every row the pattern names a
# row of each kind, so a tests-only plan that held one would be refused.
refused=$(grep -E "$not_for_tests" "$pl/every")
for kind in 'zephyr  ' 'cc      ' 'run     ' 'check   ' 'tools   check\.sh ' 'tools   board\.sh ' \
  'tools   tools/check_' 'tools   tools/board_' 'clippy  yakogl-'; do
  expect "tests: the pattern refuses a '$kind' row" "^plan  $kind" "$refused"
done
# a fixture a tool outside tests/ reads is every row
expect "tests: a fixture a tool reads is every row" 'scopes: all' "$(plan tests/fixtures/v3d_texref.txt)"
# The claims of the back ends' crates and of the scan's directories.
want tools/check_tree_key_scan.py tools
want driver/samples/zephyr/gl_test/check/src/main.rs samples
want tools/precompile/src/main.rs precompile
want driver/samples/zephyr/gl_test/src/main_am62p.c samples
want src/pvr/ffi_layout_check.c pvr
# a back end's crate is its GPU's: its manifest, its root, its build script
want src/pvr/Cargo.toml pvr
want src/pvr/lib.rs pvr
want src/pvr/hooks.rs pvr
want src/pvr/build.rs pvr
want src/vivante/Cargo.toml vivante
want src/vivante/lib.rs vivante
want src/vivante/hooks.rs vivante
want src/vivante/build.rs vivante
want src/v3d/Cargo.toml v3d
want src/v3d/lib.rs v3d
want src/v3d/hooks.rs v3d
want src/mali/Cargo.toml mali
want src/mali/lib.rs mali
want src/mali/hooks.rs mali
want src/core/gpu/pvr.rs pvr
want src/core/gpu/pvr/target_keys.rs pvr
want src/core/gpu/vivante.rs vivante
want src/core/gpu/vivante/profile.rs vivante
# The tree key row lists the tree (its reads are every file): every .rs
# file the scan reads reaches it, and so does any other path.
treekey='^plan  tools   tree key: every path a test names is under TEST_TREE_PATHS$'
for p in "${treekey_paths[@]}"; do
  expect "tree key: $p reaches its row" "$treekey" "$(plan "$p")"
done
# --local: a shared-layer change runs the local set only
out=$(cat "$pl/local")
expect "local: fmt" '^plan  cargo fmt --check$' "$out"
expect "local: the PowerVR compiler suite" '^plan  test    host-test,gpu-powervr,shaderc-online$' "$out"
expect "local: the GC7000 compiler suite" '^plan  test    host-test,gpu-vivante,shaderc-online$' "$out"
expect "local: the V3D suite" '^plan  test    host-test,gpu-v3d,shaderc-online,no-shader-table \(--lib' "$out"
expect "local: the gl_test arms" '^plan  cc      gl_test.c ' "$out"
expect "local: the tree key row" "$treekey" "$out"
expect "local: no report-es2 pair" '^skip  test    host-test,gpu-powervr,shaderc-online,report-es2$' "$out"
expect "local: no image" '^skip  zephyr  am62p gl_test image, -Werror' "$out"
expect "local: no table proof" '^skip  gen     precompiled table gpu-powervr:' "$out"
expect "local: a script row of the local set" '^plan  tools   check.sh --jobs: ' "$out"
# One gap: its shaderc-online rows compile tests/es3_shaderc_corpus.rs, and the
# plans here run without the dEQP corpus (DEQP_GLES3_TEST_DIR unset above).
expect "local: the summary says so" '^check.sh: [0-9]+ ok, 0 failed, 1 gap\(s\).*skipped \(--local HEAD, scopes: all\)' "$out"
# The local set is small beside the whole plan (40 of 807 rows on 2026-12-03).
# The bound says --local trimmed the plan: at most a tenth of the rows, never
# a count of rows, which every new local row would move (the old bound, 9 to
# 39 rows, made main red when the Mali rows brought the set to 40).
local_ok=$(printf '%s\n' "$out" | sed -nE 's/^check\.sh: ([0-9]+) ok, .*$/\1/p' | tail -n 1)
local_skip=$(printf '%s\n' "$out" | sed -nE 's/^check\.sh: [0-9]+ ok, .* ([0-9]+) skipped \(--local HEAD.*$/\1/p' | tail -n 1)
checks=$((checks + 1))
if [ -n "$local_ok" ] && [ -n "$local_skip" ] && [ "$local_ok" -ge 9 ] && [ $((local_ok * 10)) -le $((local_ok + local_skip)) ]; then :; else
  echo "FAIL local: the set is at least 9 rows and at most a tenth of the plan: ${local_ok:-?} ok, ${local_skip:-?} skipped"; fails=$((fails + 1))
fi
expect "local: the corpus gap" '^gap   es3_shaderc_corpus: no dEQP GLES3 corpus at' "$out"
out=$(cat "$pl/local_v3d")
expect "local on a V3D change: the whole V3D scope" '^plan  zephyr  rpi4 ' "$out"
# Every row, from the full plan with what reaches each row
# (YAKOGL_CHECK_PLAN=reach). Nothing below names a row or a path of the tree:
# the rows are the plan's, the paths are the files the rows name.
reach_plan=$(cat "$pl/listing")
checks=$((checks + 1))
if ! grep -q $'^plan  .*\treach ' <<<"$reach_plan"; then
  echo "FAIL YAKOGL_CHECK_PLAN=reach: no plan line says what reaches its row"; fails=$((fails + 1))
fi
# A change of each file a row names (a test target it runs, a tracked path in
# its label; for a row of a check.rows file, a file its command or its input
# key names) plans the row.
checks=$((checks + 1))
if own=$(printf '%s\n' "$reach_plan" | python3 -I tools/check_row_reach.py --own-files); then
  echo "ok: every row is planned by a change of each file it names ($(printf '%s\n' "$own" | sed -n 's/^checked //p') row and file pairs)"
else
  echo "FAIL a row is not planned by a change of a file it names:"
  printf '%s\n' "$own" | grep -v '^checked ' | sed 's/^/  /'
  fails=$((fails + 1))
fi
# The control: a row of another scope that names a test file is refused.
checks=$((checks + 1))
control=$(printf 'plan  test    stand-in (tests/es3_tf_api.rs)\treach mali; tests\n' |
  python3 -I tools/check_row_reach.py --own-files)
case "$control" in
*"tests/es3_tf_api.rs: a change of it does not plan 'test    stand-in (tests/es3_tf_api.rs)'"*) ;;
*) echo "FAIL the own-files check accepts a row a change of its file does not reach: $control"; fails=$((fails + 1)) ;;
esac
# Every scope a row names is one a path selects: a row under a scope no path
# maps to runs in the full plan only, never for a change of its files. The
# scopes a path can have are the words the arms of path_scopes() set, the
# scopes of the claims of the check.rows files (tools/check_rows.py
# --claims; a row block's `scope:` claims no path), and `local`, the mark
# of the --local set.
checks=$((checks + 1))
selectable=" all local $( { sed -n '/^path_scopes() {$/,/^}$/p' tools/check.sh tools/gate/*.sh |
  sed -nE 's/.*\) PATH_SCOPES="?([a-z0-9 ]+)"? ;;$/\1/p'
  python3 -I tools/check_rows.py --claims | cut -f3; } |
  tr ' ' '\n' | grep . | sort -u | tr '\n' ' ')"
# (a row with no scope, which declares its reads, names none)
bad=$(printf '%s\n' "$reach_plan" | sed -n $'s/^plan  \\(.*\\)\treach \\([^;]\\{1,\\}\\); tests.*$/\\2\t\\1/p' |
  while IFS=$'\t' read -r row_scopes label; do
    for w in $row_scopes; do
      case "$selectable" in *" $w "*) ;; *) echo "  '$label': scope '$w'" ;; esac
    done
  done)
[ -z "$bad" ] || { echo "FAIL row scopes no path selects:"; printf '%s\n' "$bad"; fails=$((fails + 1)); }
# tools/check_row_reach.py answers as check.sh does: for the paths check.sh
# planned above, the rows it plans, gaps and skips are check.sh's, and so is
# the line that names the scopes. The runner's own row that depends on the
# other rows chosen (the tier tables) is left out on both sides.
runner_rows='^[a-z]+ gen     precompiled tables for the tier configurations$'
for k in docs:docs/standalone-boot.md full:src/gl/draw.rs tests:tests/es3_tf_api.rs v3d:src/v3d/job.rs \
  pan_shc:tools/mali/pan_shc.c board:driver/boards/st/stm32mp257f_dk/board.yml; do
  checks=$((checks + 1))
  said=$(plan "${k#*:}" | grep -E '^(plan|gap|skip) |^check.sh: --changed' | sed -E 's/^(plan|gap|skip) +/\1 /' |
    grep -vE "$runner_rows" | sort)
  got=$(grep -E '^(plan|gap|skip) |^check.sh: --changed' "$pl/${k%%:*}" | sed -E 's/ +\[[0-9?]+s\]$//; s/^(plan|gap|skip) +/\1 /' |
    grep -vE "$runner_rows" | sort)
  d=$(diff <(printf '%s\n' "$said") <(printf '%s\n' "$got") | grep '^[<>]')
  [ -z "$d" ] || {
    echo "FAIL check_row_reach.py and check.sh differ on a change of ${k#*:}:"
    printf '%s\n' "$d" | sed 's/^< /  check_row_reach.py only: /; s/^> /  check.sh only: /'
    fails=$((fails + 1))
  }
done
# A change of tools/check.sh runs the rows whose definition it changed
# (rows_changed_by_script): the plans of the cases started above.
heavy='^plan  test    host-test,gpu-powervr$'
# a comment of the set-up: no row changed; the gate's own self-tests still run
out=$(cat "$pl/script.comment")
expect "script, comment: no row changed" '^check.sh: tools/check.sh and the check.rows files changed the definition of 0 row\(s\)' "$out"
expect "script, comment: the --jobs self-test runs (it reads check.sh)" '^plan  tools   check.sh --jobs: ' "$out"
expect "script, comment: the scope self-test runs" '^plan  tools   check.sh --changed: ' "$out"
expect "script, comment: the test cache self-test runs" '^plan  tools   check.sh test cache: ' "$out"
# the api coverage rows' program (tools/gate/rows/tools-capi.sh) does not
# name check.sh: a change of a comment runs neither them nor the build
expect "script, comment: the api coverage row does not run" '^skip  tools   api coverage: gl2.h \+ egl.h vs exported vs eglGetProcAddress$' "$out"
expect "script, comment: nor the build of the archive it reads" '^skip  build   yakogl-capi \(no_std\)$' "$out"
expect "script, comment: a test row does not run" "^skip  test    host-test,gpu-powervr$" "$out"
# a function rows call (knobs_file_tests): those rows, and no other
out=$(cat "$pl/script.wrapper")
expect "script, wrapper: its rows run" '^plan  test    host-test,gpu-vivante,shaderc-online,test-knobs \(tests/gc_kick_diff.rs, every declared test\)$' "$out"
expect "script, wrapper: a row that does not call it does not" "^skip  test    host-test,gpu-powervr$" "$out"
# a function a function of the rows calls (nextest_verdict, through cargo_test)
out=$(cat "$pl/script.called")
expect "script, called by a wrapper: a row of cargo_test runs" "$heavy" "$out"
expect "script, called by a wrapper: a row outside cargo_test does not" '^skip  tools   check-common-unchanged-selftest.sh ' "$out"
# a row the base did not have
out=$(cat "$pl/rows.new_row")
expect "script, new row: it runs" '^plan  no Mesa reference in the artefact$' "$out"
expect "script, new row: another does not" "^skip  test    host-test,gpu-powervr$" "$out"
# a variable only a function of the row reads
out=$(cat "$pl/script.variable")
expect "script, variable: the row whose function reads it runs" '^plan  no test knob in the artefact$' "$out"
expect "script, variable: another does not" "^skip  test    host-test,gpu-powervr$" "$out"
# the machinery: every row, and the reason names each part
out=$(cat "$pl/script.machinery")
for why in fn:run_row setup shell; do
  expect "script, machinery $why: every row" "^      every row: tools/check.sh \(outside the row definitions: ([^ ]+ )*$why( [^ ]+)*\)$" "$out"
done
expect "script, machinery: the test row runs" "$heavy" "$out"
same "script, machinery: every row that declares its reads runs" "" \
  "$(comm -12 <(rows skip "$out" | sort -u) <(readers | sort -u))"
# a part of the script is the script: its definitions say what a change of
# it reaches, not its claim (every row)
out=$(cat "$pl/script.part_comment")
expect "script, a part's comment: no row changed" '^check.sh: tools/check.sh and the check.rows files changed the definition of 0 row\(s\)' "$out"
expect "script, a part's comment: the scope self-test runs" '^plan  tools   check.sh --changed: ' "$out"
expect "script, a part's comment: a test row does not run" "^skip  test    host-test,gpu-powervr$" "$out"
out=$(cat "$pl/script.part_machinery")
expect "script, a part's function no row calls: every row" '^      every row: tools/check.sh \(outside the row definitions: fn:path_scopes\)$' "$out"
expect "script, a part's function no row calls: the test row runs" "$heavy" "$out"
# the same two from a base commit: the base's script loads that commit's part
out=$(cat "$pl/rows.part_comment")
expect "script, a part's comment in the base commit: no row changed" '^check.sh: tools/check.sh and the check.rows files changed the definition of 0 row\(s\)' "$out"
expect "script, a part's comment in the base commit: a test row does not run" "^skip  test    host-test,gpu-powervr$" "$out"
out=$(cat "$pl/rows.part_machinery")
expect "script, a part's function in the base commit: every row" '^      every row: tools/check.sh \(outside the row definitions: fn:path_scopes\)$' "$out"
expect "script, a part's function in the base commit: the test row runs" "$heavy" "$out"
# a merge base from before the rule: every row
out=$(cat "$pl/script.old_base")
expect "script, old base: every row" "^      every row: tools/check.sh \(the merge base's script cannot list its row definitions\)$" "$out"
expect "script, old base: the test row runs" "$heavy" "$out"
# a row's command, with another path: the changed row, its scope's rows
out=$(cat "$pl/rows.command")
expect "script, command: the path's scopes" '^check.sh: --changed HEAD: 2 path\(s\), scopes: mali $' "$out"
expect "script, command: the row runs" '^plan  no table in the artefact$' "$out"
expect "script, command: a row of the path's scope" '^plan  clippy  host-test,gpu-mali,shaderc-online,no-shader-table$' "$out"
expect "script, command: another does not" "^skip  test    host-test,gpu-powervr$" "$out"
# a planned reader of a lane plans the lane's skipped writer before it
out=$(cat "$pl/lane_pull")
capi='plan  build   yakogl-capi (no_std)'
order "lane pull: the capi build before the api coverage that reads its archive" "$capi" \
  'plan  tools   api coverage: gl2.h + egl.h vs exported vs eglGetProcAddress' "$out"
expect "lane pull: the plan says why the build runs" \
  "^      \\(planned for 'tools   api coverage: gl2.h \\+ egl.h vs exported vs eglGetProcAddress': it reads lane capi-debug, which that row writes\\)$" "$out"
expect "lane pull: the other api coverage row is left out" '^left  tools   api coverage: 0 ES 2.0 core .* \(--only\)$' "$out"
# and in every plan check.sh made here: each planned row that reads a lane
# (r:NAME) comes after a planned row that writes it (the plans from the
# listing leave the tier tables' writer out, as the runner's own row)
checks=$((checks + 1))
mapfile -t lane_plans < <(grep -lrsI --exclude-dir=objects --exclude-dir=base --exclude-dir=reach '^plan  ' "$pl")
if ! got=$(python3 -I tools/check_row_reach.py --lanes "${lane_plans[@]}" < "$pl/listing"); then
  echo "FAIL a reader of a lane is planned without its writer:"
  printf '%s\n' "$got" | sed 1d | sed 's/^/  /'
  fails=$((fails + 1))
fi
# A change of a check.rows file (the rows cases started above).
out=$(cat "$pl/rows.claim_removed")
expect "rows, a claim removed: its path is named" "^check.sh: the claims of 1 path\(s\) changed; they reach the scopes they had and have: .*selftestprobe" "$out"
expect "rows, a claim removed: not every row" "^skip  test    host-test,gpu-powervr$" "$out"
checks=$((checks + 1))
claim_now=$(tools/check.sh --scope-of "$claim_path" | cut -d' ' -f2-)
for w in $claim_now; do
  grep -qE "^check.sh: --changed HEAD: .*scopes: (.* )?$w( |$)" <<<"$out" ||
    { echo "FAIL rows, a claim removed: the scope $w the path has now is not reached"; fails=$((fails + 1)); }
done
out=$(cat "$pl/rows.row_changed")
expect "rows, a row block changed: one row changed" "^check.sh: tools/check.sh and the check.rows files changed the definition of 1 row\(s\)" "$out"
checks=$((checks + 1))
grep -qxF "plan  ${first_block[2]}" <<<"$out" ||
  { echo "FAIL rows, a row block changed: the row '${first_block[2]}' is not planned"; fails=$((fails + 1)); }
expect "rows, a row block changed: no scope is reached" "^check.sh: --changed HEAD: 1 path\(s\), scopes: none\$" "$out"
expect "rows, a row block changed: not every row" "^skip  test    host-test,gpu-powervr$" "$out"
expect "rows, a row block changed: the scope self-test runs" '^plan  tools   check.sh --changed: ' "$out"
# of the rows that declare their reads, exactly the rows that read the file
# (and that row, if it is one); no other row of its directory's claim
same "rows, a row block changed: that row and the rows that read the file" \
  "$( { readers "${first_block[1]}"; readers | grep -xF -- "${first_block[2]}"; } | sort -u)" \
  "$(comm -12 <(rows 'plan|gap' "$out" | sort -u) <(readers | sort -u))"
out=$(cat "$pl/rows.refused")
# (the reason may be the refusal or what it leaves out of the base's rows:
# a key function no row of the refused base uses is machinery there)
expect "rows, a refused base: every row" "^      every row: " "$out"
expect "rows, a refused base: the heavy row runs" "$heavy" "$out"
# an engine change with a row change in the same diff: the engine wins,
# every row (the machinery base above, with the check.rows file of the
# changed row among the paths)
out=$(cat "$pl/script.machinery_rows")
expect "rows and engine: every row" "^      every row: tools/check.sh \(outside the row definitions: " "$out"
expect "rows and engine: the heavy row runs" "$heavy" "$out"
# The root is the physical path and the locale is C: the --quick plan is the
# same from a symlink to the checkout and under a locale the host lacks.
plan_rows() { grep -E '^(plan|skip|gap)  '; }
qp_real=$(YAKOGL_CHECK_PLAN=1 tools/check.sh --quick 2>&1 | plan_rows)
qp_link=$(mktemp -d)
ln -s "$PWD" "$qp_link/yk"
qp_sym=$(cd "$qp_link/yk" && YAKOGL_CHECK_PLAN=1 tools/check.sh --quick 2>&1 | plan_rows)
qp_loc=$(LANG=xx_XX.UTF-8 LC_ALL= YAKOGL_CHECK_PLAN=1 tools/check.sh --quick 2>&1 | plan_rows)
rm -rf "$qp_link"
checks=$((checks + 1))
[ -n "$qp_real" ] || { echo "FAIL plan --quick: empty"; fails=$((fails + 1)); }
same "plan --quick: from a symlinked path, the same plan" "$qp_real" "$qp_sym"
same "plan --quick: under an uninstalled locale, the same plan" "$qp_real" "$qp_loc"
check_wants
echo "check_scope_selftest: $checks checks run (planned $checks), $fails failed"
[ "$fails" -eq 0 ]
