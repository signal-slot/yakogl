#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The console MCP's text back into the console's bytes, for tools/board.sh
pi5's console file (BOARD_UART=file:<path>, the header's "The pi5 console
file").

usage: python3 -I tools/console_unescape.py [--since N] --json < replies >> <console file>
       python3 -I tools/console_unescape.py < escaped-text >> <console file>

--json: stdin is one or more serial_read replies as the MCP gave them (JSON
  objects, one after the other; a heredoc of the reply copied verbatim). Each
  reply's "output" is written out with the MCP's own escapes undone: the MCP
  shows a control byte other than TAB, CR and LF (and a byte that is not
  UTF-8) as the four characters \\xNN; TAB, CR and LF are only JSON escapes,
  and a backslash of the console is not escaped at all (measured on the Pi 5
  console's MCP, 2026-11-28). So \\xNN becomes the byte NN and every other
  character, a backslash included, is itself (UTF-8). The replies must follow
  one another (each from_offset the last next_offset; with --since N the
  first must start at N): a gap is exit 3, nothing written. Each reply's
  "bytes" is compared with what was written: they differ only where the
  console itself printed the four characters \\xNN (the MCP's escape cannot be
  told from them), which is warned on stderr. One summary line goes to
  stderr: "console-unescape: from F next N, B bytes, more M, truncated T".
Without --json: stdin is the escaped text itself, the "output" string as it
  reads inside the reply's quotes: the JSON escapes are undone (\\r, \\n, \\t,
  \\\\, \\", \\/, \\b, \\f, \\uXXXX), and the MCP's \\xNN (there \\\\xNN)
  becomes the byte NN; a bare \\xNN is taken as the byte too. Every other
  character is itself (UTF-8); the input's own line breaks are dropped (the
  text carries its \\r\\n, and a heredoc adds a final newline).

Exit codes: 0 written; 2 usage or unreadable input; 3 a gap between replies.
Its checks: section 7 of tools/board/selftest/tryboot_selftest.sh.
"""
import json
import re
import sys

XNN = re.compile(r"\\x([0-9a-fA-F]{2})")
TEXT = re.compile(r"\\\\?x([0-9a-fA-F]{2})|\\u([0-9a-fA-F]{4})|\\([rntbf\\\"/])|[\r\n]")
SIMPLE = {"r": b"\r", "n": b"\n", "t": b"\t", "b": b"\b", "f": b"\f", "\\": b"\\", '"': b'"', "/": b"/"}


def usage(code):
    print(__doc__.split("\n\n", 2)[1], file=sys.stderr if code else sys.stdout)
    sys.exit(code)


def enc(s):
    return s.encode("utf-8", "surrogateescape")


def mcp_bytes(s):
    """The MCP's escape undone: \\xNN only, everything else as it is."""
    parts, last = [], 0
    for m in XNN.finditer(s):
        parts.append(enc(s[last : m.start()]))
        parts.append(bytes([int(m.group(1), 16)]))
        last = m.end()
    parts.append(enc(s[last:]))
    return b"".join(parts)


def text_bytes(s):
    """The JSON escapes and the MCP's \\xNN of the text inside the quotes."""
    parts, last = [], 0
    for m in TEXT.finditer(s):
        parts.append(enc(s[last : m.start()]))
        if m.group(1):  # the MCP escape, \\xNN or \xNN
            parts.append(bytes([int(m.group(1), 16)]))
        elif m.group(2):  # a JSON \uXXXX
            parts.append(chr(int(m.group(2), 16)).encode("utf-8", "surrogatepass"))
        elif m.group(3):
            parts.append(SIMPLE[m.group(3)])
        # else: a line break of the input itself, dropped
        last = m.end()
    parts.append(enc(s[last:]))
    return b"".join(parts)


def err(msg):
    print("console-unescape: " + msg, file=sys.stderr)


def replies_of(data):
    dec = json.JSONDecoder()
    replies, i = [], 0
    while True:
        while i < len(data) and data[i] in " \t\r\n":
            i += 1
        if i >= len(data):
            return replies
        try:
            obj, i = dec.raw_decode(data, i)
        except ValueError as e:
            err(f"not a serial_read reply: {e}")
            sys.exit(2)
        if not isinstance(obj, dict) or not isinstance(obj.get("output"), str):
            err('a reply without an "output" string')
            sys.exit(2)
        replies.append(obj)


def main(argv):
    as_json, since = False, None
    args = list(argv)
    while args:
        a = args.pop(0)
        if a == "--json":
            as_json = True
        elif a == "--since" or a.startswith("--since="):
            v = a[len("--since=") :] if a.startswith("--since=") else (args.pop(0) if args else "")
            if not v.isdigit():
                err("--since takes a byte offset and goes with --json")
                return 2
            since = int(v)
        elif a in ("-h", "--help"):
            usage(0)
        else:
            usage(2)
    if since is not None and not as_json:
        err("--since takes a byte offset and goes with --json")
        return 2
    data = sys.stdin.buffer.read().decode("utf-8", "surrogateescape")
    out = sys.stdout.buffer
    if not as_json:
        out.write(text_bytes(data))
        return 0
    replies = replies_of(data)
    if not replies:
        err("no reply on stdin")
        return 2
    want, chunks = since, []
    for r in replies:
        fr, nx = r.get("from_offset"), r.get("next_offset")
        if want is not None and fr is not None and fr != want:
            err(f"gap: a reply starts at {fr}, expected {want}; nothing written")
            return 3
        b = mcp_bytes(r["output"])
        said = r.get("bytes")
        if isinstance(said, int) and said != len(b):
            err(f"warning: the reply from {fr} says {said} bytes, {len(b)} written (the console printed a literal \\xNN?)")
        chunks.append(b)
        want = nx if nx is not None else want
    out.write(b"".join(chunks))
    first, last = replies[0], replies[-1]
    more = str(last.get("more")).lower()
    trunc = str(any(r.get("truncated") for r in replies)).lower()
    err(
        f"from {first.get('from_offset')} next {last.get('next_offset')}, "
        f"{sum(len(c) for c in chunks)} bytes, more {more}, truncated {trunc}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
