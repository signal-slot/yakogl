# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The parts of the tree a changed path can break: a path's scopes
# (scopes_of, path_scopes, the claims of the check.rows files) and the tree
# key scan's own. A part of tools/check.sh, which loads it before it reads
# its arguments (--scope-of answers from here).

# The parts of the tree a changed path can break. `all` is every row; the
# others name the rows below that carry them in a `scope` line. The claims
# are conservative on purpose: a shared layer, a generated file's generator,
# or a path no check.rows claims selects everything, and a wrong `skip` here is
# what the full run in CI exists to catch. A row that declares its reads
# (a script row) has no scope: the paths its `reads:` globs match reach it
# (tools/gate/select.sh, wanted).
# scopes_of <path> leaves the answer in SCOPES_OF, with no command
# substitution.
scopes_of() {
  path_scopes "$1"
  SCOPES_OF=$PATH_SCOPES
  return 0
}
scope_of_path() {
  scopes_of "$1"
  echo "$SCOPES_OF"
}
# The Rust sources the tree key scan reads (tools/check_tree_key_scan.py, the
# row "tree key: every path a test names is under TEST_TREE_PATHS"). The row
# passes this list to the scan. A `*` is one path component for the scan.
TREE_KEY_SCAN_DIRS=(src tests tools/yakogl-tools/src tools/precompile/src driver/rust/src
  'driver/samples/zephyr/*/check/src')
# OWNED[<path>]: the scopes the check.rows files give the path
# (tools/check_rows.py --scopes; the directory that claims it, or `all`).
# Loaded for many paths in one run (owned_scopes_load) before path_scopes
# reads it, as it may run in a subshell ($(scope_of_path)); a path not loaded, or a
# collector that refuses the tree, is `all`.
declare -A OWNED=()
owned_scopes_load() {
  local line
  [ $# -gt 0 ] || return 0
  while IFS= read -r line; do
    OWNED[${line%% *}]=${line#* }
  done < <(python3 -I tools/check_rows.py --scopes "$@" 2>/dev/null)
}
# The scopes of <path>, before the tree key scan's, in PATH_SCOPES.
path_scopes() {
  case "$1" in
  # A document reaches no row by a scope: no scoped row reads one. The rows
  # that read documents (the scripts under tools/ read README.md, the notes
  # and the tables under docs/, website/ and the .md fixtures) are script
  # rows, and each names the documents it reads in its `reads:`, which the
  # trace of every run holds it to (tools/check_reads.py check-row).
  # A document among test data or fixtures reaches the rows of its
  # directory's claim as well: a test that lists or loads the directory
  # (tests/mali_ref's Reference::load reads tools/mali/testdata/) reads
  # it with the data, so the claim's rows are its readers
  # (tools/check_scope_readers.py). Unclaimed, it is `all`.
  */testdata/*.md | */fixtures/*.md) PATH_SCOPES="docs ${OWNED[$1]:-all}" ;;
  docs/* | */*.md | *.md | website/* | NOTICE | LICENSE* | .github/* | records/* | .gitignore) PATH_SCOPES=docs ;;
  # A claim decides what every path under it reaches, as an edit of this
  # script does.
  check.rows | */check.rows) PATH_SCOPES=all ;;
  # Any other path: the check.rows file of the directory that claims it.
  *) PATH_SCOPES=${OWNED[$1]:-all} ;;
  esac
}
