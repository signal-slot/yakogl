#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# deps-env.sh -- the project's dependency layout, as environment lines.
#
# Everything the gate and the board tools need that is not in the repository
# lives in one directory per host, in connected's layout for this project:
# $CONNECTED_DEPS_DIR when connected set it (a farm agent's turn), else
# ~/.local/share/connected/deps/yakogl (for now, the old directory on a
# machine without it: the CI machines' image, until it is built fresh;
# deps_env.py OLD_HOME_LAYOUT, issue #25361). A host that keeps a tree
# elsewhere links it into that directory under the entry's path. The entries (names, paths,
# markers, how to build each, its downloads and packages) are in
# tools/cts/deps.toml, the one place; a change that adds a gate row needing an
# external tree adds its entry there in the same commit.
# .github/workflows/gate.yml and the board recipes read the names from here.
#
#   tools/cts/deps-env.sh [board]
#     Print NAME=value lines for `$GITHUB_ENV` or `export $(...)`: the gate's
#     entries, and with a board (am62p | imx8mp | rpi_4b | rpi_5 | nanopc_t6 |
#     verdin_imx95 | ok3572_c) that board's too.
#   tools/cts/deps-env.sh --present [board]
#     The same lines for the entries whose marker is there only (a missing
#     tree prints nothing, so a consumer sees it unset). tools/check.sh loads
#     its inputs this way: a row that tests "is the variable set" then gaps
#     on a missing tree instead of failing on it.
#   tools/cts/deps-env.sh --layout
#     Print the layout directory (for scripts that need a path in it).
#   tools/cts/deps-env.sh --check [board]
#     One "ok" or "missing" line per entry; exit 1 when an entry is
#     missing. Each entry is checked by a file that only a usable tree has
#     (the marker shown on the line), so an empty directory or a venv
#     without west is "missing", not "ok". A missing entry is reported,
#     never skipped: a gate run without it would be a gap, not a pass. This
#     is what every host and image is judged by.
#   tools/cts/deps-env.sh --build [--board <board>] NAME...
#   tools/cts/deps-env.sh --build-missing [board]
#     Make entries (NAME is the name or an alias): fetch the entry's inputs
#     into <layout>/downloads (sha256 checked; a download that is cut or
#     meets a busy server is tried up to four times, 5, 20 and 60 s apart),
#     run its `build` with $DEPS set to the layout, and check the marker
#     afterwards. A build's whole output goes to
#     <layout>/logs/<NAME>-<utc>.log; a timestamped start and end line (exit
#     status, seconds) frame it, and a failed build prints the log's last 200
#     lines and its path before its 'failed' line. An entry that is
#     present is never touched; entries it `requires` are made first; an
#     entry without a build (the firmware header) is reported and fails the
#     run. For hosts and images, run on purpose. Install the packages first
#     (--packages).
#   tools/cts/deps-env.sh --build-job
#     --build of the entries marked `job_built = true` in deps.toml: the ones
#     the gate job builds itself when its machine lacks them (cheap, from
#     pinned inputs), because the image is older than they are. The gate
#     builds no other entry. The marks are the one list:
#     .github/workflows/gate.yml runs this, and tools/env/gate-warm-check.sh
#     reads the same marks, both from the tree being tested, so a workflow
#     file older than the tree cannot disagree with it.
#   tools/cts/deps-env.sh --build-image
#     --build of the entries of one board that the gate image holds beside
#     the board-less ones: those a gate row names as `$NAME` (check.sh's
#     ROW_PATHS; today DEQP_STAGE1 of imx8mp), each with its own board. Run
#     by tools/env/build-gate-image.sh and gate.yml's job `image`; of the jobs
#     that check only by the full run on main, for now (gate-env's input
#     board-trees, issue #33911). Exit 1 when one is not made.
#   tools/cts/deps-env.sh --packages <apt|portage|brew>
#     The distribution packages of all entries, one per line, for a host or
#     image recipe (tools/setup-gate-host.sh uses it).
#
# GLSLANG is glslangValidator on PATH (a distro package, tools/setup-gate-host.sh).
# Needs python3 >= 3.11 (tomllib), a gate requirement anyway.
#
# MESA_ETNA_TREE (issues #7, #1281) is the one entry outside deps.toml: the
# Mesa 26.2.1 etnaviv tree of tools/vivante/gate_st.sh and
# gen_shader_table.py --st, made on purpose by
# tools/vivante/mesa-etna-build.sh under <layout>/mesa-etna-26.2.1. The
# printing forms add it only when that script's --check says the tree is
# complete, so a host without it sees it unset (a gap), and --check, --build
# and the gate workflow's refusal of a missing entry do not count it. --check
# still names it, in one `note` line after the table: where the tree goes,
# what builds it and what tells its state. The line is the same text whether
# the tree is built or not, and never changes --check's exit status:
# tools/check.sh's test cache key reads every line of --check, and the three
# ST tree rows (tools/vivante/gate_st_tree.sh) build a missing tree during a
# run (network once, about 10 minutes; a gap only when that fails), so a line
# that followed the tree's state would change the key in the middle of a run.
set -euo pipefail
HERE=$(dirname "${BASH_SOURCE[0]}")
etna_check_line() {
  local layout
  layout=$(python3 -I "$HERE/deps_env.py" --layout 2>/dev/null) || return 0
  printf 'note     MESA_ETNA_TREE  outside deps.toml, not counted here: %s/mesa-etna-26.2.1/mesa-26.2.1, built by tools/vivante/mesa-etna-build.sh (its --check says whether the tree is complete)\n' "$layout"
}
for a in "$@"; do
  case $a in
  --check)
    rc=0
    python3 -I "$HERE/deps_env.py" "$@" || rc=$?
    etna_check_line
    exit "$rc" ;;
  --layout | --build | --build-missing | --build-job | --build-image | --packages)
    exec python3 -I "$HERE/deps_env.py" "$@" ;;
  esac
done
python3 -I "$HERE/deps_env.py" "$@"
etna=$(python3 -I "$HERE/deps_env.py" --layout)/mesa-etna-26.2.1
if etna_line=$("$HERE/../vivante/mesa-etna-build.sh" --check "$etna" 2>/dev/null); then
  echo "$etna_line"
fi
