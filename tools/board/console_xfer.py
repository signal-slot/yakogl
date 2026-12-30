# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""A file to a Linux root shell on a serial console, no round trip per chunk.

A module for the board runners (tools/board/); no command line. Its self-test
is tools/board/selftest/console_xfer_selftest.sh.

    send_file(con, "/dir/file", data, allow=lcheck)

The data goes in segments of SEGMENT bytes. For each segment one line is typed
at the shell (receive_line()): it cuts the file to the segment's offset, says
it is ready, takes base64 lines from the tty until a line END, appends what
they decode to, and prints the file's size and the segment's sha256. The lines
of a segment are sent without a wait between them, so a transfer has two
round trips a segment (ready, result) and one more for the whole file's
sha256, however many lines there are.

A segment that does not match is sent again on its own (the cut makes that
safe), ATTEMPTS times in all; then XferError. Whatever ends a transfer early,
the receiving line is ended with Ctrl-C and the console drained until the
shell answers again; the partial file stays.

Why the receiver is a shell loop into a group: the loop leaves at END and at
nothing else, and `cat` takes the rest when base64 stops early (a damaged
line, a full disk), so segment lines are not left for the shell to run. A
reader that stops at a line (sed, head) may read one line too many, and an
end by Ctrl-D would log the shell out when the receiver is gone already.

The console `con` has what the runners' class Console has:
    con.send(bytes)
    con.wait([(name, regex, anchored)], timeout, since) -> (name, end) or
        (None, None); with no pattern it only reads the console for `timeout`
    con.buf, everything received so far
The caller is at the shell's prompt; `stty -echo` before the transfer is
advised (with the echo on it works too, the echo is only read and dropped).
"""
import base64
import hashlib
import re
import time

SEGMENT = 64 * 1024        # file bytes a segment: what one damaged byte costs again
LINE = 1024                # base64 characters a line; the tty takes 4095 in canonical mode
END = "."                  # the line that ends a segment; not a base64 character
LINE_BPS = 11520           # bytes a second at 115200 8N1 (10 bits a byte)
OUTSTANDING_MAX = 2048     # bytes sent and, by LINE_BPS, not yet out of the bridge
CHUNK = 256                # bytes a con.send()
ATTEMPTS = 4               # times a segment is sent before the transfer stops
REPLY_S = 20.0             # seconds for an answer of the shell, past the line time
PROMPT_S = 2.0             # seconds for the prompt after an answer
IDLE_S = 0.3               # a console silent this long is drained

RC = "; echo yk-rc=$?"     # the end of every line typed at the shell, as in imx8mn.sh
PATH = r"/[A-Za-z0-9._/-]+"
DATA_LINE = r"[A-Za-z0-9+/=]{1,%d}" % LINE

_READY = re.compile(rb"yk-rx=(\d+)\r?\n")
_RC = re.compile(rb"yk-rc=(\d+)\r?\n")
_SIZE = re.compile(rb"^\s*(\d+)\s*$", re.M)
_SHA = re.compile(rb"^([0-9a-f]{64})  ", re.M)
_PROMPT = re.compile(rb"[#$] ?$")


class XferError(Exception):
    """The transfer stopped; the shell answers again unless the text says not."""


_RECEIVE = ("dd if=/dev/null of={p} bs={b} seek={k} 2>/dev/null; echo yk-rx=$?; "
            "while IFS= read -r l && [ \"$l\" != " + END + " ]; do echo \"$l\"; done | "
            "{{ base64 -d >> {p}; cat > /dev/null; }}; wc -c < {p}; "
            "dd if={p} bs={b} skip={k} 2>/dev/null | sha256sum")
_WHOLE = "sha256sum {p}"
_SYNC = "echo yk-sync={n}"


def receive_line(path, k, segment=SEGMENT):
    """The line, without RC, that receives segment number k of path."""
    return _RECEIVE.format(p=path, b=segment, k=k)


def line_forms(path=PATH):
    """Regexes of every line typed at the shell, each without RC and without
    anchors (as the entries of imx8mn.sh's LALLOW); `path` is the regex of the
    files allowed. What the receiving line then reads is DATA_LINE and END."""
    def form(template, **fields):
        text = re.escape(template.format(**{f: "@%s@" % f for f in fields}))
        for f, rx in fields.items():
            text = text.replace(re.escape("@%s@" % f), rx)
        return text
    p = "(?:%s)" % path
    return [form(_RECEIVE, p=p, b="[0-9]{1,7}", k="[0-9]{1,6}"),
            form(_WHOLE, p=p), form(_SYNC, n="[0-9]{1,6}")]


_FORMS = [re.compile("(?:" + f + ")" + re.escape(RC)) for f in line_forms()]


def segments(n, segment=SEGMENT):
    """Segments for n bytes; an empty file takes one."""
    return max(1, -(-n // segment))


def exchanges(n, segment=SEGMENT):
    """Round trips of an undamaged transfer of n bytes."""
    return 2 * segments(n, segment) + 1


def stream(part):
    """What is sent for one segment: base64 lines, an empty line (so that END
    stays a line of its own when the newline before it is lost), END."""
    text = base64.b64encode(part)
    lines = [text[i:i + LINE] for i in range(0, len(text), LINE)]
    return b"".join(x + b"\n" for x in lines) + b"\n" + END.encode() + b"\n"


def expected_seconds(n, rtt=0.0, segment=SEGMENT, rate=LINE_BPS):
    """Seconds an undamaged transfer of n bytes takes: the base64 lines and the
    typed lines at the line rate, and `rtt` seconds for each round trip."""
    count = segments(n, segment)
    text = 4 * sum(-(-size // 3) * times for size, times in
                   ((segment, n // segment), (n % segment, 1)))
    newlines = -(-text // LINE) + count
    typed = len(receive_line("/" + "x" * 40, count, segment) + RC) + 1 + len(END) + 2
    return (text + newlines + count * typed) / rate + exchanges(n, segment) * rtt


class _Link:
    """The console with the sending paced and every typed line checked."""

    def __init__(self, con, allow, rate):
        self.con, self.allow, self.rate = con, allow, rate
        self.empty_at = 0.0     # when the bridge has sent all it was given
        self.syncs = 0

    def send(self, data):
        for i in range(0, len(data), CHUNK):
            part = data[i:i + CHUNK]
            while True:
                now = time.monotonic()
                ahead = max(0.0, self.empty_at - now) * self.rate
                over = ahead + len(part) - OUTSTANDING_MAX
                if over <= 0:
                    break
                self.con.wait([], over / self.rate, len(self.con.buf))
            self.con.send(part)
            # the bridge may have had it only when send() returned: a drain
            # counted from before would put more than OUTSTANDING_MAX on it
            self.empty_at = max(time.monotonic(), self.empty_at) + len(part) / self.rate

    def type(self, body):
        """Types a line at the shell; the console offset before it."""
        line = body + RC
        if not any(f.fullmatch(line) for f in _FORMS) or (self.allow and not self.allow(line)):
            raise XferError("a line outside the allowed forms: %s" % body[:80])
        mark = len(self.con.buf)
        self.send(line.encode() + b"\r")
        return mark

    def answer(self, regex, since):
        """(the match's number, its end), or (None, None) when none came."""
        left = max(0.0, self.empty_at - time.monotonic())
        name, end = self.con.wait([("answer", regex, False)], left + REPLY_S, since)
        if not name:
            return None, None
        return int(list(regex.finditer(bytes(self.con.buf[since:end])))[-1].group(1)), end

    def prompt(self, since):
        self.con.wait([("prompt", _PROMPT, True)], PROMPT_S, since)

    def drain(self):
        end = time.monotonic() + REPLY_S
        while time.monotonic() < end:
            seen = len(self.con.buf)
            self.con.wait([], IDLE_S, seen)
            if len(self.con.buf) == seen:
                return

    def recover(self):
        """Ends whatever runs and drains; True when the shell answers.

        The empty line is for the process Ctrl-C ends: when it has not run
        since (a loaded board, a bridge that passes both on at once), the read
        it sits in still returns input, at most one line, before the signal
        takes it. Without the empty line that is the start of the sync line,
        or all of it."""
        for _ in range(3):
            mark = len(self.con.buf)
            self.con.send(b"\x03")
            left = max(0.0, self.empty_at - time.monotonic())
            self.con.wait([("prompt", _PROMPT, True)], left + PROMPT_S, mark)
            self.drain()
            self.send(b"\r")
            self.syncs += 1
            mark = self.type(_SYNC.format(n=self.syncs))
            told = re.compile(rb"yk-sync=(%d)\r?\n" % self.syncs)
            _, end = self.answer(told, mark)
            if end is not None and self.answer(_RC, end)[1] is not None:
                self.prompt(end)
                return True
        return False


def _one(link, path, k, part, segment):
    """Sends segment k once: None when it arrived, else what was wrong."""
    mark = link.type(receive_line(path, k, segment))
    cut, at = link.answer(_READY, mark)
    if cut is None:
        if not link.recover():
            raise XferError("the shell does not answer")
        return "the receiving line did not start"
    if cut:
        link.send(b"\n" + END.encode() + b"\n")
        _, end = link.answer(_RC, at)
        if end is None and not link.recover():
            raise XferError("the shell does not answer")
        link.prompt(end or len(link.con.buf))
        return "cannot write it (dd: %d)" % cut     # or a damaged line: worth another sending
    link.send(stream(part))
    rc, end = link.answer(_RC, at)
    if rc is None:
        if not link.recover():
            raise XferError("the shell does not answer")
        return "no result came back"
    link.prompt(end)
    text = bytes(link.con.buf[at:end]).replace(b"\r", b"")
    size, sha = _SIZE.findall(text), _SHA.findall(text)
    want = k * segment + len(part)
    if not size or not sha:
        return "an unreadable result"
    if int(size[-1]) != want:
        return "the file has %d bytes, not %d" % (int(size[-1]), want)
    if sha[-1].decode() != hashlib.sha256(part).hexdigest():
        return "the sha256 differs"
    return None


def send_file(con, path, data, allow=None, segment=SEGMENT, rate=LINE_BPS, note=None):
    """Writes data to path on the board; returns the number of segments sent
    again. XferError when a segment does not arrive in ATTEMPTS sendings (a path
    that cannot be written ends so) or when the whole file's sha256 differs. `allow`
    is asked about each full line typed at the shell (the runner's lcheck),
    `note` is called with a text for each segment sent again."""
    if not re.fullmatch(PATH, path):
        raise XferError("not a path this module types: %r" % path)
    link = _Link(con, allow, rate)
    again = 0
    try:
        for k in range(segments(len(data), segment)):
            part = data[k * segment:(k + 1) * segment]
            for attempt in range(1, ATTEMPTS + 1):
                wrong = _one(link, path, k, part, segment)
                if wrong is None:
                    break
                text = "segment %d of %s, sending %d of %d: %s" % (k, path, attempt, ATTEMPTS, wrong)
                if attempt == ATTEMPTS:
                    raise XferError(text)
                again += 1
                if note:
                    note(text)
        mark = link.type(_WHOLE.format(p=path))
        rc, end = link.answer(_RC, mark)
        if rc is None:
            raise XferError("no sha256 of %s came back" % path)
        link.prompt(end)
        got = _SHA.findall(bytes(con.buf[mark:end]).replace(b"\r", b""))
        if rc or not got or got[-1].decode() != hashlib.sha256(data).hexdigest():
            raise XferError("the sha256 of the whole %s differs" % path)
    except BaseException as e:
        # the console itself may be what failed: the first error is the one to tell
        try:
            back = link.recover()
        except Exception:
            back = False
        if isinstance(e, XferError) and not back:
            raise XferError("%s; the shell does not answer" % e) from e
        raise
    return again
