#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""t6-lease-transcript.py - the lease's serial_read output as the plain
transcript the NanoPC-T6 U-Boot tools read (plan #408, item
lease-transcript-tool).

usage: python3 -I tools/cts/t6-lease-transcript.py OUT IN...
           [--from-offset N] [--from-line REGEX] [--to-line REGEX]

The T6 U-Boot sessions on the farm type through the lease's MCP serial tools
(serial_write, serial_expect, serial_read). prompt-reads.py (next, record)
and prompt-go.py (check, judge) read a plain transcript instead: LF lines,
no CR, no NUL, no stray 0xFF, in the form of the console part of
driver/tools/uboot-t6/testdata/prompt-reads/section4-2026-11-12.txt. This
tool writes that transcript to OUT ('-' is stdout).

IN is one saved serial_read output per file, in one of these forms:

  - a JSON object with the console bytes under "text", "data" or "output"
    (or a string "content") and its offsets: "offset" (or "start_offset", "start", "from_offset")
    for the first byte, "next_offset" (or "end_offset") for the byte after
    the last; "since" (the offset asked for) is used only when neither is
    present. "truncated": true is allowed when the offsets place the chunk
    (the bytes the ring buffer dropped lie before it, and a later chunk's
    gap check finds any hole); a truncated chunk the offsets cannot place
    is refused.
  - a JSON list of such objects, or an MCP tool result
    {"content": [{"type": "text", "text": ...}]} whose text is one of them.
  - plain text with no offsets: allowed as the only IN.

Control bytes may come escaped: \\xNN is the byte NN, \\\\ one backslash,
\\r \\n \\t \\0 CR, LF, TAB and NUL; anything else after a backslash is kept
as it is. Offsets count the decoded bytes, so a chunk whose next_offset -
offset differs from its decoded length is refused (a hole or a decoding
this tool does not know).

The chunks are joined in offset order (the order of the IN arguments does
not matter); each must start at the previous one's next_offset. Then:
--from-offset N drops the bytes before offset N; CR, NUL and 0xFF are
removed; the text starts at the first line matching --from-line (default
'Hit any key to stop autoboot') and ends at the first later line matching
--to-line (included), or at the end. Trailing empty lines are dropped and
the last line ends in LF.

Exit: 0 written; 2 usage (bad option, bad regex, bad N); 3 input unusable
(unreadable, no console text, no line matches --from-line or --to-line,
--from-offset past the end); 4 the bytes are not one unbroken run: an
offset gap or overlap between chunks, a chunk whose offsets do not match
its length, several IN where one has no offsets, a truncated chunk without
offsets, or --from-offset before the first chunk. On exit 3 or 4 OUT is
not written.

Standard library only; host only. Self-test:
tools/cts/t6-lease-transcript-selftest.sh.
"""
import json
import re
import sys

DEFAULT_FROM = r"Hit any key to stop autoboot"
TEXT_KEYS = ("text", "data", "output")
START_KEYS = ("offset", "start_offset", "start", "from_offset")
NEXT_KEYS = ("next_offset", "end_offset")
USAGE = ("usage: t6-lease-transcript.py OUT IN... [--from-offset N] "
         "[--from-line REGEX] [--to-line REGEX]")

ESCAPE = re.compile(rb"\\(x[0-9A-Fa-f]{2}|[\\rnt0])")
SIMPLE = {b"\\": b"\\", b"r": b"\r", b"n": b"\n", b"t": b"\t", b"0": b"\0"}


class Fail(Exception):
    def __init__(self, code, msg):
        super().__init__(msg)
        self.code = code


def unescape(raw):
    """Bytes with \\xNN-style escapes -> the console bytes."""
    def one(m):
        e = m.group(1)
        if e[:1] == b"x":
            return bytes([int(e[1:], 16)])
        return SIMPLE[e]
    return ESCAPE.sub(one, raw)


def pick(obj, keys):
    for k in keys:
        if obj.get(k) is not None:
            return k, obj[k]
    return None, None


def is_offset(v):
    return isinstance(v, int) and not isinstance(v, bool) and v >= 0


def chunk_of(obj, where):
    """One serial_read JSON object -> {where, start, next, data, truncated}."""
    _, body = pick(obj, TEXT_KEYS)
    if body is None:
        body = obj.get("content")
    if not isinstance(body, str):
        raise Fail(3, f"{where}: no console text under any of "
                      f"{TEXT_KEYS + ('content',)}")
    data = unescape(body.encode("utf-8", "surrogateescape"))
    truncated = obj.get("truncated") is True
    _, start = pick(obj, START_KEYS)
    _, nxt = pick(obj, NEXT_KEYS)
    _, since = pick(obj, ("since",))
    for name, v in (("offset", start), ("next_offset", nxt), ("since", since)):
        if v is not None and not is_offset(v):
            raise Fail(3, f"{where}: {name} {v!r} is not an offset")
    placed = start is not None or nxt is not None
    if start is None and nxt is not None:
        start = nxt - len(data)
        if start < 0:
            raise Fail(4, f"{where}: next_offset {nxt} is less than the "
                          f"chunk's {len(data)} bytes")
    if start is None and since is not None:
        start = since
    if truncated and not placed:
        raise Fail(4, f"{where}: truncated, and no offset or next_offset "
                      f"places the bytes that are left")
    if start is not None and nxt is None:
        nxt = start + len(data)
    if start is not None and nxt - start != len(data):
        raise Fail(4, f"{where}: offsets {start}..{nxt} span {nxt - start} "
                      f"bytes, the text decodes to {len(data)}")
    return {"where": where, "start": start, "next": nxt, "data": data,
            "truncated": truncated}


def chunks_of(value, where):
    if isinstance(value, list):
        out = []
        for i, v in enumerate(value):
            out.extend(chunks_of(v, f"{where}[{i}]"))
        return out
    if isinstance(value, dict):
        content = value.get("content")
        if isinstance(content, list) and pick(value, TEXT_KEYS)[1] is None:
            out = []
            for i, part in enumerate(content):
                if isinstance(part, dict) and isinstance(part.get("text"), str):
                    out.extend(text_chunks(part["text"].encode(
                        "utf-8", "surrogateescape"), f"{where}.content[{i}]"))
            if not out:
                raise Fail(3, f"{where}: tool result with no text part")
            return out
        return [chunk_of(value, where)]
    raise Fail(3, f"{where}: neither a serial_read object nor a list of them")


def text_chunks(raw, where):
    """A file's (or a tool result part's) bytes -> its chunks."""
    head = raw.lstrip()[:1]
    if head in (b"{", b"["):
        try:
            value = json.loads(raw.decode("utf-8"))
        except ValueError:
            value = None
        if isinstance(value, (dict, list)):
            return chunks_of(value, where)
    return [{"where": where, "start": None, "next": None,
             "data": unescape(raw), "truncated": False}]


def load(path):
    try:
        with open(path, "rb") as f:
            raw = f.read()
    except OSError as e:
        raise Fail(3, f"{path}: {e.strerror or e}")
    return text_chunks(raw, path)


def join(chunks, from_offset):
    unplaced = [c for c in chunks if c["start"] is None]
    if unplaced and len(chunks) > 1:
        raise Fail(4, f"{unplaced[0]['where']}: no offsets, and there are "
                      f"{len(chunks)} chunks to put in order")
    if unplaced:
        if from_offset is not None:
            raise Fail(4, f"{unplaced[0]['where']}: no offsets, so "
                          f"--from-offset cannot be placed")
        return chunks[0]["data"]
    chunks = sorted(chunks, key=lambda c: (c["start"], c["next"]))
    for prev, c in zip(chunks, chunks[1:]):
        if c["start"] != prev["next"]:
            kind = "gap" if c["start"] > prev["next"] else "overlap"
            raise Fail(4, f"offset {kind}: {c['where']} starts at "
                          f"{c['start']}, {prev['where']} ended at "
                          f"{prev['next']}")
    for c in chunks[1:]:
        if c["truncated"]:
            print(f"t6-lease-transcript: note: {c['where']} says truncated; "
                  f"its offsets join the previous chunk", file=sys.stderr)
    base, end = chunks[0]["start"], chunks[-1]["next"]
    data = b"".join(c["data"] for c in chunks)
    if from_offset is None:
        return data
    if from_offset < base:
        raise Fail(4, f"--from-offset {from_offset} is before the first "
                      f"chunk's offset {base}")
    if from_offset > end:
        raise Fail(3, f"--from-offset {from_offset} is past the end {end}")
    return data[from_offset - base:]


def parse(argv):
    opts = {"--from-offset": None, "--from-line": DEFAULT_FROM,
            "--to-line": None}
    pos = []
    i = 0
    while i < len(argv):
        a = argv[i]
        name, eq, val = a.partition("=")
        if name in opts:
            if not eq:
                if i + 1 >= len(argv):
                    raise Fail(2, f"{a} needs a value\n{USAGE}")
                i += 1
                val = argv[i]
            opts[name] = val
        elif a.startswith("--") or (a.startswith("-") and a != "-"):
            raise Fail(2, f"unknown option {a}\n{USAGE}")
        else:
            pos.append(a)
        i += 1
    if len(pos) < 2:
        raise Fail(2, USAGE)
    fo = opts["--from-offset"]
    if fo is not None:
        if not re.fullmatch(r"[0-9]+", fo):
            raise Fail(2, f"--from-offset {fo!r} is not an offset")
        fo = int(fo)
    try:
        rf = re.compile(opts["--from-line"])
        rt = None if opts["--to-line"] is None else re.compile(opts["--to-line"])
    except re.error as e:
        raise Fail(2, f"bad regex: {e}")
    return pos[0], pos[1:], fo, rf, rt


def transcript(data, rf, rt):
    for b in (b"\r", b"\0", b"\xff"):
        data = data.replace(b, b"")
    lines = data.decode("utf-8", "replace").split("\n")
    first = next((k for k, ln in enumerate(lines) if rf.search(ln)), None)
    if first is None:
        raise Fail(3, f"no line matches --from-line {rf.pattern!r}")
    lines = lines[first:]
    if rt is not None:
        last = next((k for k, ln in enumerate(lines)
                     if k > 0 and rt.search(ln)), None)
        if last is None:
            raise Fail(3, f"no line after the --from-line match matches "
                          f"--to-line {rt.pattern!r}")
        lines = lines[:last + 1]
    while lines and lines[-1] == "":
        lines.pop()
    return "".join(ln + "\n" for ln in lines)


def main(argv):
    out, ins, fo, rf, rt = parse(argv)
    chunks = []
    for p in ins:
        chunks.extend(load(p))
    text = transcript(join(chunks, fo), rf, rt)
    n = text.count("\n")
    if out == "-":
        sys.stdout.write(text)
    else:
        try:
            with open(out, "w", encoding="utf-8", newline="\n") as f:
                f.write(text)
        except OSError as e:
            raise Fail(3, f"{out}: {e.strerror or e}")
        print(f"t6-lease-transcript: {n} lines from {len(chunks)} chunk(s) "
              f"-> {out}")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main(sys.argv[1:]))
    except Fail as e:
        print(f"t6-lease-transcript: {e}", file=sys.stderr)
        sys.exit(e.code)
