#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The self-test of tools/cts/imx8mn-gles2-families/, the cause families of the
# i.MX 8M Nano EVK (GC7000UL rev 0x6203, vivante-imx8mn) dEQP-GLES2 record, in
# the directory form of tools/cts/slices.py families (one <family>.txt a family):
#   - the directory's form: every file parses (slices.py read_rule_dir), every
#     regex compiles, every file opens with the two SPDX lines and says its
#     cause in '#' lines, every family id is of a known kind (ns-, qw-, cw-,
#     fail-, crash-, runner-), every glob is under dEQP-GLES2.;
#   - the rules classify the messages of tools/cts/testdata/imx8mn-gles2-families/
#     messages.tsv (case, board message, expected family), and no fixture case
#     is named by two families;
#   - the overlap check sees a case two families name (a copy of the directory
#     with one family's rule copied into another family).
# It reads no record: a result pull request is never blocked by it, and it
# keeps no count of the rules or of the tree. Host only, a second.
#
#   tools/cts/imx8mn-gles2-families-selftest.sh   prints "imx8mn-gles2-families-selftest: N checks passed, M failed"
# gate-row: row: tools   imx8mn-gles2-families-selftest.sh (imx8mn-gles2-families/ parses and classifies its message fixture)
# gate-row: run: no_board_env bash tools/cts/imx8mn-gles2-families-selftest.sh
set -uo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
passed=0 failed=0
check() { checks_ran; if [ "$2" -eq 0 ]; then passed=$((passed + 1)); echo "  ok    $1"; else failed=$((failed + 1)); echo "  FAIL  $1"; sed 's/^/        /' <<< "$3"; fi; }
# families_check <rule dir>: the form and fixture checks; prints what is wrong
families_check() {
python3 -I - "$HERE" "$1" <<'PY'
import contextlib, importlib.util, io, os, re, sys
here, path = sys.argv[1], sys.argv[2]
spec = importlib.util.spec_from_file_location("slices", os.path.join(here, "slices.py"))
sl = importlib.util.module_from_spec(spec)
spec.loader.exec_module(sl)
bad = []
err = io.StringIO()
try:
    with contextlib.redirect_stderr(err):
        rules = sl.read_rule_dir(path)
except SystemExit:
    print("read_rule_dir refused the directory: " + err.getvalue().strip())
    sys.exit(1)
spdx = ["# SPDX-License-Identifier: Apache-2.0", "# SPDX-FileCopyrightText: 2026 Signal Slot, Inc."]
for name in sorted(os.listdir(path)):
    fam = name[:-4]
    lines = open(os.path.join(path, name), encoding="utf-8").read().splitlines()
    if lines[:2] != spdx:
        bad.append("%s: does not open with the two SPDX lines" % name)
    if not any(l.startswith("# ") and fam not in l and "SPDX" not in l for l in lines):
        bad.append("%s: no '#' line says the cause" % name)
    if not re.fullmatch(r"(ns|qw|cw|fail|crash|runner)-[a-z0-9-]+", fam):
        bad.append("%s: unknown kind of family id %r" % (name, fam))
for fam, globs, _, _, where, _, _ in rules:
    if not all(g.startswith("dEQP-GLES2.") for g in globs):
        bad.append("%s: a glob outside dEQP-GLES2." % where)
fx = os.path.join(here, "testdata", "imx8mn-gles2-families", "messages.tsv")
for n, l in enumerate(open(fx, encoding="utf-8"), 1):
    l = l.rstrip("\n")
    if not l.strip() or l.startswith("#"):
        continue
    case, msg, want = l.split("\t")
    names = sorted({r[0] for r in rules if sl.rule_matches(r, case, msg)})
    if len(names) > 1:
        bad.append("fixture line %d: %s is named by %s" % (n, case, ", ".join(names)))
        continue
    got = names[0] if names else "unclassified"
    if got != want:
        bad.append("fixture line %d: %s %r gives %s, want %s" % (n, case, msg[:60], got, want))
for b in bad:
    print(b)
sys.exit(1 if bad else 0)
PY
}
out=$(families_check "$HERE/imx8mn-gles2-families" 2>&1)
check "family files' form and fixture classification" "$?" "$out"
tmp=$(mktemp -d "${TMPDIR:-/tmp}/imx8mn-gles2-families-selftest-XXXXXX")
trap 'rm -rf "$tmp"' EXIT
cp -r "$HERE/imx8mn-gles2-families" "$tmp/rules"
grep -v '^#' "$tmp/rules/ns-multisample.txt" | grep . >> "$tmp/rules/ns-clip-control.txt"
out=$(families_check "$tmp/rules" 2>&1)
[ $? -ne 0 ] && grep -q "is named by ns-clip-control, ns-multisample" <<< "$out"
check "a case two families name is refused" "$?" "$out"
echo "imx8mn-gles2-families-selftest: $passed checks passed, $failed failed"
checks_end || exit 1
[ "$failed" -eq 0 ]
