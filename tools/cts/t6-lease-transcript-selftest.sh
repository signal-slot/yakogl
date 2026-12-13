#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
# gate-reads: tools/cts/t6-lease-transcript.py tools/cts/testdata/t6-lease-transcript/*.json
# gate-reads: tools/cts/testdata/t6-lease-transcript/console.expected
# gate-reads: tools/cts/testdata/t6-lease-transcript/cut-810c.expected
# gate-reads: tools/cts/testdata/t6-lease-transcript/raw-crlf.txt
#
# t6-lease-transcript-selftest.sh - tools/cts/t6-lease-transcript.py without a
# board (plan #408, item lease-transcript-tool).
#
#   bash tools/cts/t6-lease-transcript-selftest.sh
#
# The fixtures under tools/cts/testdata/t6-lease-transcript/ (README.md there)
# are synthetic and redacted. Every good form (raw CRLF bytes with NUL and
# 0xFF, one escaped JSON chunk, two chunks in either argument order, a JSON
# list, an MCP tool result) gives console.expected byte for byte; the cut
# options give their own expected files; a gap, an overlap, a bad span and an
# unplaced truncated chunk exit 4 without writing OUT; usage exits 2 and an
# unusable input 3.
#
# Host only; scratch under ${TMPDIR:-$PWD}, never /tmp.
set -u
here=$(cd "$(dirname "$0")" && pwd)
T="$here/t6-lease-transcript.py"
F="$here/testdata/t6-lease-transcript"
tmp=$(mktemp -d "${TMPDIR:-$PWD}/t6-lease-transcript.XXXXXX") || exit 1
trap 'rm -rf "$tmp"' EXIT
fails=0
n=0

# case NAME WANT_RC EXPECTED_FILE|- ARGS... (OUT is $tmp/out, put first)
case_() {
  local name=$1 want=$2 exp=$3 rc=0
  shift 3
  n=$((n + 1))
  rm -f "$tmp/out"
  python3 -I "$T" "$tmp/out" "$@" >"$tmp/stdout" 2>"$tmp/stderr" || rc=$?
  if [ "$rc" != "$want" ]; then
    echo "FAIL $name: exit $rc, want $want"; sed 's/^/     /' "$tmp/stderr"
    fails=$((fails + 1)); return
  fi
  if [ "$exp" = - ]; then
    if [ "$want" != 0 ] && [ -e "$tmp/out" ]; then
      echo "FAIL $name: exit $rc but OUT was written"; fails=$((fails + 1)); return
    fi
  elif ! cmp -s "$exp" "$tmp/out"; then
    echo "FAIL $name: output differs from $(basename "$exp")"
    diff "$exp" "$tmp/out" | sed 's/^/     /'
    fails=$((fails + 1)); return
  fi
  echo "ok   $name"
}

E="$F/console.expected"
# good forms: CRLF, NUL and 0xFF removed, cut at the default from-line
case_ raw-crlf-nul-ff        0 "$E" "$F/raw-crlf.txt"
case_ escaped-json           0 "$E" "$F/escaped.json"
case_ content-string         0 "$E" "$F/content-string.json"
case_ two-chunks             0 "$E" "$F/chunk-a.json" "$F/chunk-b.json"
case_ two-chunks-reversed    0 "$E" "$F/chunk-b.json" "$F/chunk-a.json"
case_ json-list              0 "$E" "$F/list.json"
case_ mcp-tool-result        0 "$E" "$F/mcp-result.json"
grep -q "truncated" "$tmp/stderr" && { echo "FAIL truncated first chunk noted as a hole"; fails=$((fails + 1)); }

# gaps and holes: exit 4, OUT not written
case_ gap                    4 - "$F/chunk-a.json" "$F/gap.json"
grep -q "offset gap" "$tmp/stderr" || { echo "FAIL gap: stderr does not name the gap"; fails=$((fails + 1)); }
case_ overlap                4 - "$F/chunk-a.json" "$F/overlap.json"
grep -q "offset overlap" "$tmp/stderr" || { echo "FAIL overlap: stderr does not name the overlap"; fails=$((fails + 1)); }
case_ same-chunk-twice       4 - "$F/chunk-a.json" "$F/chunk-a.json" "$F/chunk-b.json"
case_ span-bad               4 - "$F/chunk-a.json" "$F/span-bad.json"
case_ truncated-unplaced     4 - "$F/chunk-a.json" "$F/truncated-unplaced.json"
case_ no-offsets-several     4 - "$F/raw-crlf.txt" "$F/chunk-a.json"
case_ from-offset-no-offsets 4 - "$F/raw-crlf.txt" --from-offset 10
case_ from-offset-before     4 - "$F/chunk-a.json" "$F/chunk-b.json" --from-offset 4000

# cut lines
case_ from-to-line           0 "$F/cut-810c.expected" "$F/list.json" \
  --from-line '^=> md\.l 0xfd8d810c' --to-line '^fd8d810c:'
case_ from-to-line-eq        0 "$F/cut-810c.expected" "$F/escaped.json" \
  --from-line='^=> md\.l 0xfd8d810c' --to-line='^fd8d810c:'
case_ from-offset            0 - "$F/chunk-a.json" "$F/chunk-b.json" \
  --from-offset 4331 --from-line '^' --to-line '^fd8d810c:'
cmp -s "$F/cut-810c.expected" "$tmp/out" || { echo "FAIL from-offset: not the cut at 4331"; fails=$((fails + 1)); }
case_ from-offset-past-cut   3 - "$F/chunk-a.json" "$F/chunk-b.json" \
  --from-offset 4332 --from-line '^=> md\.l 0xfd8d810c'
case_ from-offset-past-end   3 - "$F/list.json" --from-offset 9999
case_ from-line-missing      3 - "$F/raw-crlf.txt" --from-line 'never there'
case_ to-line-missing        3 - "$F/raw-crlf.txt" --to-line 'never there'

# stdout as OUT
n=$((n + 1))
if python3 -I "$T" - "$F/escaped.json" 2>/dev/null | cmp -s "$E" -; then
  echo "ok   stdout-out"
else
  echo "FAIL stdout-out"; fails=$((fails + 1))
fi

# usage and unusable input
case_ usage-no-in            2 -
case_ unknown-option         2 - "$F/raw-crlf.txt" --nope
case_ option-no-value        2 - "$F/raw-crlf.txt" --to-line
case_ bad-regex              2 - "$F/raw-crlf.txt" --from-line '('
case_ bad-offset             2 - "$F/raw-crlf.txt" --from-offset -3
case_ missing-in             3 - "$tmp/does-not-exist"

if [ "$fails" -ne 0 ]; then
  echo "t6-lease-transcript-selftest: $fails of $n failed"
  exit 1
fi
echo "t6-lease-transcript-selftest: all $n passed"
