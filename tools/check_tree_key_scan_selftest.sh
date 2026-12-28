#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/check_tree_key_scan.py finds the paths a test names in each form and
# accepts only what is under a key: one fixture checkout per form, each of
# which the scanner must name, and one that it must pass. The fixtures are
# built here (--root), never read from the tree.
# gate-row: row: tools   tree key scan: concat!, format!, join chains, parent directories
# gate-row: run: tools/check_tree_key_scan_selftest.sh
# gate-row: scope: local
set -u
cd "$(dirname "$0")/.." || exit 2
scan=tools/check_tree_key_scan.py
tmp=$(mktemp -d "${TMPDIR:-/tmp}/tkscan.XXXXXX") || exit 2
trap 'rm -rf "$tmp"' EXIT
fail=0

# fixture <name> <rust body>: a git work tree with tests/t.rs holding the body
fixture() {
  mkdir -p "$tmp/$1/tests"
  printf '%s\n' "$2" > "$tmp/$1/tests/t.rs"
  git -C "$tmp/$1" init -q
}
# scan <name> <keyed path>...: prints the scanner's output, sets $status
run() {
  local n=$1; shift
  out=$(python3 -I "$scan" --root "$tmp/$n" --scan tests --keyed "$@" 2>&1); status=$?
}
named() { # <name> <what the output must hold> <keyed>...
  local n=$1 want=$2; shift 2
  run "$n" "$@"
  if [ "$status" -eq 1 ] && grep -qF -- "$want" <<<"$out"; then echo "ok   $n"; else echo "FAIL $n: want exit 1 naming '$want', got $status: $out"; fail=1; fi
}
clean() { # <name> <keyed>...
  local n=$1; shift
  run "$n" "$@"
  if [ "$status" -eq 0 ] && [ -z "$out" ]; then echo "ok   $n"; else echo "FAIL $n: want exit 0, got $status: $out"; fail=1; fi
}

fixture concat 'fn t() { let p = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/data/a.txt"); }'
named concat "tests/t.rs:1 /tools/data/a.txt" tools/other
fixture concat-keyed 'fn t() { let p = concat!(env!("CARGO_MANIFEST_DIR"), "/tools/data/a.txt"); }'
clean concat-keyed tools/data

fixture fmt 'fn t() { let p = format!("{ROOT}/docs/x.md"); }'
named fmt "tests/t.rs:1 {ROOT}/docs/x.md" tools/other
fixture fmt-keyed 'fn t() { let p = format!("{ROOT}/docs/x.md"); }'
clean fmt-keyed docs/x.md

fixture join 'fn t() { let p = root.join("tools").join("data").join("a.txt"); }'
named join "tests/t.rs:1 tools/data/a.txt" tools/other
fixture join-multi 'fn t() {
    let p = root
        .join("tools")
        .join("data");
}'
named join-multi "tests/t.rs:3 tools/data" tools/other
fixture join-keyed 'fn t() { let p = root.join("tools").join("data").join("a.txt"); }'
clean join-keyed tools/data

# a key below the path is no key for the path: tools/gate/a is keyed, the
# test reads the directory tools/gate
fixture parent 'fn t() { let d = "tools/gate"; }'
named parent "tests/t.rs:1 tools/gate" tools/gate/a

# a comment is not a read, a prefix test is not a read, build/test-tmp is scratch
fixture quiet '// concat!(env!("CARGO_MANIFEST_DIR"), "/tools/data/a.txt")
//! "{ROOT}/docs/x.md"
fn t() { let s = path.starts_with("tools/"); let t = "build/test-tmp/x"; }'
clean quiet tools/other

[ "$fail" -eq 0 ] && echo "check_tree_key_scan_selftest: all ok"
exit "$fail"
