#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# console-unescape.sh - the console MCP's text back into the console's bytes,
# for tools/board.sh pi5's console file (BOARD_UART=file:<path>, the header's
# "The pi5 console file").
#
#   tools/console-unescape.sh [--since N] --json < replies >> <console file>
#   tools/console-unescape.sh < escaped-text >> <console file>
#
# --json: stdin is one or more serial_read replies as the MCP gave them (JSON
#   objects, one after the other; a heredoc of the reply copied verbatim).
#   Each reply's "output" is written out with the MCP's own escapes undone:
#   the MCP shows a control byte other than TAB, CR and LF (and a byte that
#   is not UTF-8) as the four characters \xNN; TAB, CR and LF are only JSON
#   escapes, and a backslash of the console is not escaped at all (measured
#   on the Pi 5 console's MCP, 2026-11-28). So \xNN becomes the byte NN and
#   every other character, a backslash included, is itself (UTF-8). The
#   replies must follow one another (each from_offset the last next_offset;
#   with --since N the first must start at N): a gap is exit 3, nothing
#   written. Each reply's "bytes" is compared with what was written: they
#   differ only where the console itself printed the four characters \xNN
#   (the MCP's escape cannot be told from them), which is warned on stderr.
#   One summary line goes to stderr: "console-unescape: from F next N, B
#   bytes, more M, truncated T".
# Without --json: stdin is the escaped text itself, the "output" string as it
#   reads inside the reply's quotes: the JSON escapes are undone (\r, \n, \t,
#   \\, \", \/, \b, \f, \uXXXX), and the MCP's \xNN (there \\xNN) becomes
#   the byte NN; a bare \xNN is taken as the byte too. Every other character
#   is itself (UTF-8); the input's own line breaks are dropped (the text
#   carries its \r\n, and a heredoc adds a final newline).
#
# Exit codes: 0 written; 2 usage or unreadable input; 3 a gap between replies.
set -uo pipefail
json=0
since=
while [ $# -gt 0 ]; do
    case $1 in
    --json) json=1 ;;
    --since) since=${2:?--since needs an offset}; shift ;;
    --since=*) since=${1#--since=} ;;
    -h | --help) sed -n '7,34p' "$0"; exit 0 ;;
    *) sed -n '7,34p' "$0" >&2; exit 2 ;;
    esac
    shift
done
if [ -n "$since" ] && { [ "$json" = 0 ] || ! [[ $since =~ ^[0-9]+$ ]]; }; then
    echo "console-unescape: --since takes a byte offset and goes with --json" >&2
    exit 2
fi
exec python3 -I -c '
import json, re, sys

JSON = sys.argv[1] == "1"
since = int(sys.argv[2]) if sys.argv[2] else None
data = sys.stdin.buffer.read().decode("utf-8", "surrogateescape")
out = sys.stdout.buffer
XNN = re.compile(r"\\x([0-9a-fA-F]{2})")
TEXT = re.compile(r"\\\\?x([0-9a-fA-F]{2})|\\u([0-9a-fA-F]{4})|\\([rntbf\\\"/])|[\r\n]")
SIMPLE = {"r": b"\r", "n": b"\n", "t": b"\t", "b": b"\b", "f": b"\f", "\\": b"\\", "\"": b"\"", "/": b"/"}


def enc(s):
    return s.encode("utf-8", "surrogateescape")


def mcp_bytes(s):
    # the MCP escape: \xNN only, everything else as it is
    parts, last = [], 0
    for m in XNN.finditer(s):
        parts.append(enc(s[last:m.start()]))
        parts.append(bytes([int(m.group(1), 16)]))
        last = m.end()
    parts.append(enc(s[last:]))
    return b"".join(parts)


def text_bytes(s):
    parts, last = [], 0
    for m in TEXT.finditer(s):
        parts.append(enc(s[last:m.start()]))
        if m.group(1):                # the MCP escape, \\xNN or \xNN
            parts.append(bytes([int(m.group(1), 16)]))
        elif m.group(2):              # a JSON \uXXXX
            parts.append(chr(int(m.group(2), 16)).encode("utf-8", "surrogatepass"))
        elif m.group(3):
            parts.append(SIMPLE[m.group(3)])
        # else: a line break of the input itself, dropped
        last = m.end()
    parts.append(enc(s[last:]))
    return b"".join(parts)


if not JSON:
    out.write(text_bytes(data))
    sys.exit(0)

dec = json.JSONDecoder()
replies, i = [], 0
while True:
    while i < len(data) and data[i] in " \t\r\n":
        i += 1
    if i >= len(data):
        break
    try:
        obj, i = dec.raw_decode(data, i)
    except ValueError as e:
        print(f"console-unescape: not a serial_read reply: {e}", file=sys.stderr)
        sys.exit(2)
    if not isinstance(obj, dict) or not isinstance(obj.get("output"), str):
        print("console-unescape: a reply without an \"output\" string", file=sys.stderr)
        sys.exit(2)
    replies.append(obj)
if not replies:
    print("console-unescape: no reply on stdin", file=sys.stderr)
    sys.exit(2)
want = since
chunks = []
for r in replies:
    fr, nx = r.get("from_offset"), r.get("next_offset")
    if want is not None and fr is not None and fr != want:
        print(f"console-unescape: gap: a reply starts at {fr}, expected {want}; nothing written", file=sys.stderr)
        sys.exit(3)
    b = mcp_bytes(r["output"])
    if isinstance(r.get("bytes"), int) and r["bytes"] != len(b):
        print(f"console-unescape: warning: the reply from {fr} says {r['\''bytes'\'']} bytes, {len(b)} written"
              " (the console printed a literal \\xNN?)", file=sys.stderr)
    chunks.append(b)
    want = nx if nx is not None else want
out.write(b"".join(chunks))
first, last = replies[0], replies[-1]
print(f"console-unescape: from {first.get('\''from_offset'\'')} next {last.get('\''next_offset'\'')}, "
      f"{sum(len(c) for c in chunks)} bytes, more {str(last.get('\''more'\'')).lower()}, "
      f"truncated {str(any(r.get('\''truncated'\'') for r in replies)).lower()}", file=sys.stderr)
' "$json" "$since"
