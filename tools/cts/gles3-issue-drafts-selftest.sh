#!/bin/sh
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/cts/check-gles3-tree.py tools/cts/check-redaction.py
# gate-reads: tools/cts/gles3-issue-drafts.py tools/cts/gles3-triage.py tools/cts/gles3_rows.py
# gate-reads: tools/redact-diff-scan.py
# Self-test of tools/cts/gles3-issue-drafts.py on a fixture under $TMPDIR:
# a 3-row tree, a 10-case mustpass list, a rule file, a doc with the AM62P
# cause-family table, and a not-pass TSV with two build ranges. It checks
# the three drafts, the counts and their refusal, the issue links (--issue,
# the doc table, an id with #NNN), the sites, the hang rows, and that a
# board address, a serial device path and a user@host form are refused.
# The values the redaction check must refuse are built from parts at run
# time, so this file holds none of them whole (the tree's redaction scans).
set -eu
here=$(cd "$(dirname "$0")" && pwd)
tool="$here/gles3-issue-drafts.py"
: "${TMPDIR:?gles3-issue-drafts-selftest: needs TMPDIR}"
d=$(mktemp -d "$TMPDIR/gles3-issue-drafts.XXXXXX")
trap 'rm -rf "$d"' EXIT INT TERM
fails=0
fail() { echo "FAIL: $*"; fails=$((fails + 1)); }

P=dEQP-GLES3.functional
cat >"$d/tree.txt" <<EOF
# a fixture tree: three images
$P.fbo.*
$P.texture.filtering.3d.*
$P.shaders.*,$P.ext.*
EOF
for c in fbo.a fbo.b fbo.c fbo.d texture.filtering.3d.x texture.filtering.3d.y \
  shaders.m shaders.n ext.e ext.f; do echo "$P.$c"; done >"$d/must.txt"
cat >"$d/rules.txt" <<EOF
# a fixture rule file
#
# integer targets beside a float one
RC1-int-mix	$P.fbo.*	bad pixel
#1285-watchdog	$P.texture.filtering.3d.*
ns-ext	$P.ext.*
# the compiler refuses the shader
RC13-compile	$P.shaders.m
EOF
cat >"$d/doc.md" <<'EOF'
# Fixture doc

## AM62P failures by cause family

| Family | Count | Sites | Issue |
|---|---:|---|---|
| `ns-ext` | 1 | `src/gl/caps.rs:12` | #4242 |

## Root causes

### RC1. Integer targets

The mixed key, `src/target_key.rs:77` and `src/pvr/backend.rs:900-910`.

### RC2. Other

`src/other.rs:5` is not RC1's.
EOF
{
  printf '# fixture\n# rows 0-1: build aaaaaaaa, run 2026-11-22\n# rows 2: build bbbbbbbb, run 2026-11-27\n'
  printf 'Fail\t%s.fbo.a\tbad pixel at es3fFboTests.cpp:10\n' $P
  printf 'Fail\t%s.fbo.b\tbad pixel at es3fFboTests.cpp:10\n' $P
  printf 'NotSupported\t%s.fbo.c\tbad pixel format at es3fFboTests.cpp:20\n' $P
  printf 'NoResult\t%s.texture.filtering.3d.x\t\n' $P
  printf 'Fail\t%s.texture.filtering.3d.y\tImage verification failed\n' $P
  printf 'Fail\t%s.shaders.m\tCompile failed\n' $P
  printf 'QualityWarning\t%s.shaders.n\tlow precision\n' $P
  printf 'NotSupported\t%s.ext.e\tExtension not supported\n' $P
} >"$d/n.tsv"

run() {
  tsv=$1
  shift
  python3 -I "$tool" --tsv "$tsv" --tree "$d/tree.txt" --mustpass "$d/must.txt" \
    --families "$d/rules.txt" --doc "$d/doc.md" "$@"
}
has() { grep -F -- "$1" "$d/out.md" >/dev/null || fail "missing: $1"; }
hasnt() { if grep -F -- "$1" "$d/out.md" >/dev/null; then fail "unexpected: $1"; fi; }

# 1. the three drafts
if run "$d/n.tsv" >"$d/out.md" 2>"$d/err"; then :; else
  fail "exit $? on the fixture"; cat "$d/err"; fi
has '## Draft 1: comment for #313'
has '## Draft 2: comment for #1285'
has '## Draft 3: new cause-family issues'
has '3 images'
has 'Build: `aaaaaaaa` (the whole-tree build). Builds in the TSV: `aaaaaaaa`, `bbbbbbbb`.'
has '| Pass | Fail | NotSupported | QualityWarning | NoResult | Sum |'
has '| 2 | 4 | 2 | 1 | 1 | 10 |'
has '- `RC1-int-mix`: 3 (2 Fail, 1 NotSupported), no issue yet (draft 3 below)'
has '- `#1285-watchdog`: 2 (1 Fail, 1 NoResult), #1285'
has '- `ns-ext`: 1 (1 NotSupported), #4242'
has '- `unassigned`: 1 (1 QualityWarning), no family yet'
has '| 0-1 | `aaaaaaaa` | 2026-11-22 | 3 Fail, 1 NotSupported, 1 NoResult |  |'
has '| 2 | `bbbbbbbb` | 2026-11-27 | 1 Fail, 1 NotSupported, 1 QualityWarning | rerun row (not `aaaaaaaa`) |'
# 2. the hang rows
has '2 cases have the hang or the watchdog as their cause (1 Fail, 1 NoResult).'
has '| 1 | `aaaaaaaa` | 2026-11-22 | 1 Fail, 1 NoResult |'
has '- NoResult `dEQP-GLES3.functional.texture.filtering.3d.x`'
has '- Fail `dEQP-GLES3.functional.texture.filtering.3d.y` (Image verification failed)'
# 3. the new families: RC1 and RC13, not the families with an issue
has '### AM62P dEQP-GLES3: RC1-int-mix (2 Fail, 1 NotSupported)'
has '### AM62P dEQP-GLES3: RC13-compile (1 Fail)'
hasnt '### AM62P dEQP-GLES3: ns-ext'
hasnt '### AM62P dEQP-GLES3: #1285'
hasnt '### AM62P dEQP-GLES3: unassigned'
has '1 cases have no family (`unassigned`'
has 'Rule file: integer targets beside a float one'
has 'Rule file: the compiler refuses the shader'
has '- dEQP: `es3fFboTests.cpp:10` (2), `es3fFboTests.cpp:20` (1)'
has '- yakogl (docs/es3-cts-failures.md): `src/target_key.rs:77`, `src/pvr/backend.rs:900-910`'
hasnt 'src/other.rs:5'
has 'Tree rows: 0 (build `aaaaaaaa`).'
has 'First message: `bad pixel at es3fFboTests.cpp:10`'

# --examples and --issue
run "$d/n.tsv" --examples 1 >"$d/out.md" 2>"$d/err" || fail "--examples 1: exit $?"
has '- ... and 2 more'
run "$d/n.tsv" --issue RC1-int-mix=77 --issue 'RC13-compile=#78' >"$d/out.md" 2>"$d/err" || fail "--issue: exit $?"
has '- `RC1-int-mix`: 3 (2 Fail, 1 NotSupported), #77'
has '- `RC13-compile`: 1 (1 Fail), #78'
has 'Every family has an issue.'
run "$d/n.tsv" --build bbbbbbbb >"$d/out.md" 2>"$d/err" || fail "--build: exit $?"
has '| 0-1 | `aaaaaaaa` | 2026-11-22 | 3 Fail, 1 NotSupported, 1 NoResult | rerun row (not `bbbbbbbb`) |'

# a 4th column wins over the rule file
sed "s/^\(Fail	$P.shaders.m	Compile failed\)\$/\1	RC99-own/" "$d/n.tsv" >"$d/n4.tsv"
run "$d/n4.tsv" >"$d/out.md" 2>"$d/err" || fail "4th column: exit $?"
has '### AM62P dEQP-GLES3: RC99-own (1 Fail)'

# exit 2: usage and missing input
st=0; run "$d/n.tsv" --issue RC1 >/dev/null 2>&1 || st=$?
[ "$st" -eq 2 ] || fail "--issue without a number: exit $st, want 2"
st=0; run "$d/missing.tsv" >/dev/null 2>&1 || st=$?
[ "$st" -eq 2 ] || fail "missing TSV: exit $st, want 2"

# exit 1, nothing on stdout: the counts do not add up
refused() {
  st=0; run "$1" >"$d/out.md" 2>"$d/err" || st=$?
  [ "$st" -eq 1 ] || fail "$2: exit $st, want 1"
  [ ! -s "$d/out.md" ] || fail "$2: printed drafts"
  grep -F -- "$3" "$d/err" >/dev/null || { fail "$2: no '$3' on stderr"; cat "$d/err"; }
}
{ cat "$d/n.tsv"; printf 'Fail\t%s.fbo.a\tagain\n' $P; } >"$d/dup.tsv"
refused "$d/dup.tsv" "a case twice" "case twice in the TSV"
{ cat "$d/n.tsv"; printf 'Fail\t%s.fbo.zz\tx\n' $P; } >"$d/out-of-list.tsv"
refused "$d/out-of-list.tsv" "a case outside the mustpass" "not in the mustpass list"

# exit 1, nothing on stdout: the redaction check refuses
dot=.; at=@; col=:
v4="10${dot}1${dot}2${dot}3"
v6="fd00${col}${col}1${col}2"
dev="/dev/""tty""USB0"
uh="root${at}lab-board7"
for bad in "$v4" "$v6" "$dev" "$uh"; do
  # the first message of RC1-int-mix, which draft 3 prints
  sed "s|^\(Fail	$P.fbo.a	bad pixel\) at es3fFboTests.cpp:10\$|\1 seen on $bad|" "$d/n.tsv" >"$d/r.tsv"
  grep -F -- "$bad" "$d/r.tsv" >/dev/null || fail "fixture: $bad not in the TSV"
  refused "$d/r.tsv" "a message with a redacted value" "redaction"
  if grep -F -- "$bad" "$d/err" >/dev/null; then fail "the refusal repeats the value whole"; fi
done

if [ "$fails" -ne 0 ]; then
  echo "gles3-issue-drafts-selftest: $fails check(s) failed"
  exit 1
fi
echo "gles3-issue-drafts-selftest: ok"
