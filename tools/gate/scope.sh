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
# what the full run in CI exists to catch. A path the tree key scan reads
# reaches its row as well (scope treekey, tree_key_scope below).
# scopes_of <path> leaves the answer in SCOPES_OF, with no command
# substitution: the selftest rows ask it once for each self-test, and each
# process started there is paid at every start of this script.
scopes_of() {
  path_scopes "$1"
  SCOPES_OF=$PATH_SCOPES
  [ "$SCOPES_OF" != all ] && tree_key_scope "$1" && SCOPES_OF="$SCOPES_OF treekey"
  return 0
}
scope_of_path() {
  scopes_of "$1"
  echo "$SCOPES_OF"
}
# The Rust sources the tree key scan reads (tools/check_tree_key_scan.py, the
# row "tree key: every path a test names is under TEST_TREE_PATHS"). The row
# passes this list to the scan, and tree_key_scope reads it, so the files
# scanned and the paths that reach the row are one list. A `*` is a shell
# pattern here and one path component for the scan.
TREE_KEY_SCAN_DIRS=(src tests tools/yakogl-tools/src tools/precompile/src driver/rust/src
  'driver/samples/zephyr/*/check/src')
# 0 when a change of <path> can make the scan fail: a .rs file it reads, or
# the scan itself. TEST_TREE_PATHS is in this script, which reaches every row.
tree_key_scope() {
  local d
  [ "$1" = tools/check_tree_key_scan.py ] && return 0
  for d in "${TREE_KEY_SCAN_DIRS[@]}"; do
    # shellcheck disable=SC2254  # $d is a pattern on purpose
    case "$1" in $d/*.rs) return 0 ;; esac
  done
  return 1
}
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
  # A document reaches the tools rows as well as the docs rows. The tools rows
  # are the documents' checks: the scripts under tools/ read README.md,
  # ROADMAP.md, the notes and the tables under docs/, website/ and the .md
  # fixtures, and which row reads which document is not written down
  # anywhere. A list kept by hand here was three documents long and missed
  # the rest: #24827 changed tools/cts/RESULTS.md (removed since, #25294)
  # alone, passed with `docs`, and left cts-selftest.sh check 38 red on main
  # for 30 hours (issue #25243). So a change of any document runs every
  # tools row.
  # A document among test data or fixtures reaches the rows of its
  # directory's claim as well: a test that lists or loads the directory
  # (tests/mali_ref's Reference::load reads tools/mali/testdata/) reads
  # it with the data, so the claim's rows are its readers
  # (tools/check_scope_readers.py). Unclaimed, it is `all`.
  */testdata/*.md | */fixtures/*.md)
    PATH_SCOPES="docs tools"
    case " ${OWNED[$1]:-all} " in
    " tools " | " docs " | " docs tools ") ;;
    *) PATH_SCOPES+=" ${OWNED[$1]:-all}" ;;
    esac ;;
  docs/* | */*.md | *.md | website/*| NOTICE | LICENSE* | .github/* | records/* | .gitignore) PATH_SCOPES="docs tools" ;;
  # A claim decides what every path under it reaches, as an edit of this
  # script does.
  check.rows | */check.rows) PATH_SCOPES=all ;;
  # Any other path: the check.rows file of the directory that claims it.
  *) PATH_SCOPES=${OWNED[$1]:-all} ;;
  esac
}
