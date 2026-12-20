#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# gate-row: row: tools   ok3572_uboot_console.py: typed one-shot and phase scan
# gate-row: run: python3 -I tools/ok3572_uboot_console.py --self-test
"""Console side of the Forlinx OK3572-C typed U-Boot one-shot from /userdata.

The route (docs/notes/pre-study-ok3572-c.md, section 2.4): Linux stages the
image on /userdata (the eMMC's partition 8, ext4, U-Boot's "mmc 0:8") and
reboots; this helper stops U-Boot's autoboot, loads the file with ext4load,
compares U-Boot's md5 of the loaded bytes with the host's and types
"go <addr>". Nothing is stored: no saveenv, no environment change, no write
to the eMMC. The board's own supply has only the switch on the carrier (the
farm's power unit ok3572-c-kvm-power recovers it: a power cycle by the session
holding it) and U-Boot's prompt has no watchdog, so every path that reached
the prompt ends in "go" or "reset".

    ok3572_uboot_console.py capture HOST:PORT|DEVICE RAW STAMPED
        The console bytes unchanged to RAW, every completed line as
        "<unix time> <line>" to STAMPED, until killed. Exit 4: busy or
        unreachable.
    ok3572_uboot_console.py follow FILE RAW STAMPED
        "capture" from a console file instead of the console: FILE's bytes
        from its size at the start on, as they are appended (the session
        agent appends the leased console's serial_read replies through
        tools/console_unescape.py while the farm's serial server holds the
        bridge's one client; it also types the one-shot's lines through
        that server). Until killed. Exit 4: FILE cannot be read.
    ok3572_uboot_console.py stop-step
        File mode's stop, as the one request the session agent sends to the
        farm's serial server: a JSON list of calls ("serial_expect" with
        "text", "serial_write" with "text"), to be issued in order in ONE
        message, nothing between them (no reading of replies, no thinking).
        It waits for U-Boot proper's banner, writes STOP_STEP_EARLY spaces
        at once, waits for "Loading Environment" and writes STOP_STEP_LATE
        spaces. The step is the whole stop: a wait and a write split over
        two messages sent the keys after the autoboot check.
    ok3572_uboot_console.py probe HOST:PORT|DEVICE
        Opens the console once. 0: free. 3: unreachable. 4: "busy".
        5: accepted and closed at once.
    ok3572_uboot_console.py oneshot HOST:PORT|DEVICE RAW STAMPED FILE SIZE MD5
                            [--part D:P] [--addr 0xADDR] [--window 0xSIZE]
        "capture", and it drives the one-shot (events go to stderr as
        "ok3572-typed: <unix time> <event>"):
        1. From the line "Loading Environment" it sends STOP_KEY (a space,
           no line ending; no other key: Rockchip's hotkeys are control
           characters, Ctrl-B is the boot ROM's download) every KEY_PERIOD
           until "Hit key to stop autoboot" is printed, then waits for the
           output to go quiet. Forlinx's menu follows: "0" (no line ending)
           leaves it for the prompt "=> ".
        2. "ext4load mmc D:P ADDR FILE"; U-Boot's "N bytes read" must be
           SIZE (which must fit the window).
        3. "md5sum ADDR SIZE"; U-Boot's md5 must be MD5.
        4. "go ADDR". The capture goes on until the helper is killed.
        A step that fails after the prompt was reached types "reset"; a
        prompt that never comes (STOP_BOUND) types "reset" too and, when
        nothing resets, "1" (the menu's Reboot). A line is typed in small
        paced chunks (the UART drops bytes under a flood) and its echo is
        compared before the line ending is sent; a wrong echo is erased
        with backspaces and typed again, ECHO_TRIES times.
    ok3572_uboot_console.py lines FILE SIZE MD5 [--part] [--addr] [--window]
        The lines "oneshot" would type, one per line. Exit 2 if refused.
    ok3572_uboot_console.py check LINE...
        Exit 0 when every LINE may be typed, 2 (and why on stderr) if not.
    ok3572_uboot_console.py scan LOG [--end-re RE]
        The phases reached and one verdict. Exit 0 only for "done".
    ok3572_uboot_console.py scan LOG [--end-re RE] --image FILE
        As above, with FILE (the image's console as the board's Linux kept
        it, /sys/fs/pstore/console-ramoops-0, read after ssh answered from a
        new boot) standing for everything after LOG's go line, and Linux
        back after it. A FILE whose first line is not "OK3572:B console up"
        is not the image's and is left out (said on stderr).
    ok3572_uboot_console.py scan LOG --back
        Prints nothing. Exit 0 once the cycle is over: Linux started in a
        boot cycle after the go or the typed reset, or in a cycle in which
        U-Boot was not stopped.
    ok3572_uboot_console.py scan LOG --chained [--end-re RE]
        A row of tools/board.sh's chain (ok3572-c chain): its capture ends
        at the image's own end line, because the next cycle is the next
        row's (stopped at the prompt, not Linux). The end line after the go
        is the row's end then: done without Linux after it.
    ok3572_uboot_console.py reads HOST:PORT|DEVICE RAW STAMPED OUTDIR
        B1's read-only prompt session (docs/notes/ok3572-c-board-reads.md):
        "capture", the stop of "oneshot"'s step 1, then the fixed read
        commands READS, one after another, each answer (what U-Boot printed
        up to its next prompt) saved as OUTDIR/uboot-read-<n>-<command>.txt
        and every command's outcome in OUTDIR/uboot-reads.txt; then "reset".
        The caller gives no command: the list is this file's. Every path
        that reached the prompt ends in "reset" typed, and nothing is typed
        after it: all answered, an answer whose prompt does not come back
        (NEXT_BOUND), a wrong echo, a line the allowlist refuses, an error
        on the console, SIGTERM/SIGINT. A prompt that never comes is the
        oneshot's: "reset" typed and, when nothing resets, the menu's
        Reboot key "1" (nothing is stored either way). The capture goes on
        until killed. 0: every read answered; 2: not (reset typed);
        3: autoboot not stopped; 4: busy or unreachable; 5: no prompt.
    ok3572_uboot_console.py reads-lines
        The lines "reads" types, one per line, "reset" last.
    ok3572_uboot_console.py reads-check LINE...
        Exit 0 when every LINE is one of "reads"'s lines, 2 (why on
        stderr) if not.
    ok3572_uboot_console.py reads-split LOG OUTDIR
        The files "reads" writes, from a console log of a session typed by
        someone else (the file mode: the session agent types reads-lines
        through the farm's serial server). A line typed at the prompt that
        is not one of the reads is named in uboot-reads.txt and the verdict
        is "foreign". Exit 0 only for the verdict "answered".
    ok3572_uboot_console.py --self-test

Only four lines can be typed by "oneshot", each matched as a whole
(ALLOWED): the ext4load, the md5sum, the go and "reset". "reads" types only
READS and "reset", each matched as the whole line (check_read: setenv,
saveenv, env, mw, mmc write, erase, fastboot, ums, rockusb and every other
line are refused). Everything else is refused before its bytes are sent.

Phases (one cycle is one SPL banner):

  spl        "U-Boot SPL ..."
  uboot      "U-Boot v5 ..." (U-Boot proper)
  stopped    the prompt "=> "
  loaded     "N bytes read in M ms"
  md5        "md5 for ... ==> <md5>"
  refused    "=> reset" (the helper's refusal or timeout path)
  go         "## Starting application at 0x<addr>"
  image      "OK3572:A1" (the board glue's first raw line)
  armed      "yakogl-wdt: ok3572_c WDT0 armed at boot"
  result     --end-re's line
  image_end  "ok3572_c: <why>: PSCI SYSTEM_RESET at <n> ms"
  linux      "Starting kernel ..." / "Linux version" / "Booting Linux"

Verdicts: done (go, image, armed, image_end, then Linux in a new cycle; with
--end-re also the result), no_result (as done without --end-re's line),
not_armed (the image ran and ended without the marker), watchdog_reset (a new
cycle after go without an image_end: WDT0, since nothing else resets the
board), refused (reset typed), no_prompt (U-Boot ran on to Linux), no_go
(stopped, nothing typed took effect), not_started (no U-Boot in the log),
hang (go, then neither an end nor a new cycle; or an end and no Linux: a
capture cut off).
"""
import contextlib
import hashlib
import io
import os
import re
import select
import signal
import socket
import sys
import tempfile
import threading
import time

PROMPT = b"=> "
STOP_KEY = b" "
MENU_EXIT = b"0"        # Forlinx's menu: "0" exits to the console
MENU_REBOOT = b"1"      # and "1" reboots
ENV_LINE = b"Loading Environment"
HIT_LINE = b"Hit key to stop autoboot"
BANNER_LINE = b"\nU-Boot v5 ("   # U-Boot proper's banner: the keys go from here on
STOP_STEP_EARLY = 3     # spaces written at once after the banner
STOP_STEP_LATE = 6      # spaces written at once after ENV_LINE
KEY_PERIOD = 0.05
KEY_BOUND = 15.0        # no "Hit key" this long after the first key: go on to the quiet wait
WAIT_START_BOUND = 240.0
QUIET = 0.8
QUIET_BOUND = 8.0
STOP_BOUND = 30.0       # from the first key to the prompt
MENU_TRIES = 2
ECHO_BOUND = 5.0
ECHO_TRIES = 3
NEXT_BOUND = 90.0       # ext4load or md5sum of up to 256 MiB, then the prompt
RESET_BOUND = 8.0
CHUNK, CHUNK_GAP = 8, 0.02
BAUD = int(os.environ.get("OK3572_BAUD", "1500000"))

DEF_PART = "0:8"
DEF_ADDR = "0x60000000"
DEF_WINDOW = "0x10000000"
RESET_LINE = "reset"

ALLOWED = [
    re.compile(r"^ext4load mmc \d:\d 0x[0-9a-f]{8} /[A-Za-z0-9._-]+(/[A-Za-z0-9._-]+)*$"),
    re.compile(r"^md5sum 0x[0-9a-f]{8} 0x[0-9a-f]{1,8}$"),
    re.compile(r"^go 0x[0-9a-f]{8}$"),
    re.compile(r"^reset$"),
]

# B1's reads (docs/notes/ok3572-c-board-reads.md, "B1: U-Boot's prompt"):
# commands that print and change nothing. "mmc part" lists the partitions of
# the current device (mmc 0, the eMMC, the one U-Boot has selected); "mmc dev"
# (which selects one) is not here.
READS = ("version", "coninfo", "help", "bdinfo", "printenv", "mmc list", "mmc part")
READS_SUMMARY = "uboot-reads.txt"

KERNEL_RX = re.compile(rb"Starting kernel \.\.\.|Linux version \d|Booting Linux on physical CPU")
SPL_RX = re.compile(rb"U-Boot SPL ")
READ_RX = re.compile(r"(\d+) bytes read in \d+ ms")
MD5_RX = re.compile(r"md5 for [0-9a-fA-F]+ \.\.\. [0-9a-fA-F]+ ==> ([0-9a-f]{32})")
STAMP = re.compile(r"^(\d{9,}\.\d+) (.*)$")
# the first line of the image's console copy in pstore (ok3572_c.c's report,
# the first printk after the copy is installed, ok3572_c_pstore.c)
IMAGE_FIRST = "OK3572:B console up"

PHASE_RX = [
    ("spl", re.compile(r"U-Boot SPL ")),
    ("uboot", re.compile(r"^U-Boot (?!SPL)\S+ \(")),
    ("stopped", re.compile(r"^=> ?")),
    ("loaded", READ_RX),
    ("md5", MD5_RX),
    ("refused", re.compile(r"^=> reset\s*$")),
    ("go", re.compile(r"## Starting application at 0x[0-9a-fA-F]+")),
    ("image", re.compile(r"OK3572:A1")),
    ("armed", re.compile(r"yakogl-wdt: ok3572_c WDT0 armed at boot")),
    ("image_end", re.compile(r"ok3572_c: .*PSCI SYSTEM_RESET at \d+ ms")),
    ("linux", re.compile(KERNEL_RX.pattern.decode())),
]
ALL_PHASES = ["spl", "uboot", "stopped", "loaded", "md5", "refused", "go", "image", "armed",
              "result", "image_end", "linux"]


# ---------------------------------------------------------------- the lines

def check_line(line):
    """None if the line may be typed, else why not."""
    if not isinstance(line, str) or not line:
        return "an empty line"
    for rx in ALLOWED:
        if rx.match(line):
            if ".." in line:
                return "a '..' in the path"
            return None
    return "refused: not one of the one-shot's four lines (ext4load, md5sum, go, reset)"


def check_read(line):
    """None if the line is one of the reads or "reset", else why not."""
    if isinstance(line, str) and (line in READS or line == RESET_LINE):
        return None
    return "refused: not one of the reads (%s) or reset" % ", ".join(READS)


def oneshot_lines(path, size, md5, part=DEF_PART, addr=DEF_ADDR, window=DEF_WINDOW):
    """(load, md5sum, go) lines, or raises ValueError with why."""
    if not re.match(r"^\d+$", str(size)) or int(size) <= 0:
        raise ValueError("SIZE must be a positive decimal number of bytes")
    if not re.match(r"^[0-9a-f]{32}$", md5 or ""):
        raise ValueError("MD5 must be 32 lower-case hex digits")
    if not re.match(r"^\d:\d$", part or ""):
        raise ValueError("--part must be D:P")
    for v in (addr, window):
        if not re.match(r"^0x[0-9a-f]{1,8}$", v or ""):
            raise ValueError("--addr and --window must be 0x and lower-case hex")
    if int(size) > int(window, 16):
        raise ValueError("SIZE %s does not fit the window %s" % (size, window))
    a = "0x%08x" % int(addr, 16)
    lines = ("ext4load mmc %s %s %s" % (part, a, path),
             "md5sum %s 0x%x" % (a, int(size)),
             "go %s" % a)
    for ln in lines + (RESET_LINE,):
        why = check_line(ln)
        if why:
            raise ValueError("line '%s': %s" % (ln, why))
    return lines


# ---------------------------------------------------------------- the console

class _Tty:
    """A serial device with the few socket calls the loops use."""

    def __init__(self, path):
        import termios
        self.fd = os.open(path, os.O_RDWR | os.O_NOCTTY)
        try:
            attr = termios.tcgetattr(self.fd)
            attr[0] = attr[1] = attr[3] = 0
            attr[2] = termios.CS8 | termios.CREAD | termios.CLOCAL
            attr[4] = attr[5] = getattr(termios, "B%d" % BAUD)
            attr[6][termios.VMIN], attr[6][termios.VTIME] = 0, 0
            termios.tcsetattr(self.fd, termios.TCSANOW, attr)
        except Exception:
            os.close(self.fd)
            raise
        self.t = None

    def settimeout(self, t):
        self.t = t

    def recv(self, n):
        r, _, _ = select.select([self.fd], [], [], self.t)
        if not r:
            raise socket.timeout()
        try:
            return os.read(self.fd, n)
        except OSError:
            return b""

    def sendall(self, b):
        while b:
            b = b[os.write(self.fd, b):]

    def close(self):
        os.close(self.fd)


def stop_step():
    """The file-mode stop as one list of serial-server calls, run in one request.

    The wait for the banner and every key write are in the same list, so
    no agent round trip lies between the line waited for and the keys.
    """
    return ([{"call": "serial_expect", "text": BANNER_LINE.decode()}]
            + [{"call": "serial_write", "text": STOP_KEY.decode() * 4}] * STOP_STEP_EARLY
            + [{"call": "serial_expect", "text": ENV_LINE.decode()}]
            + [{"call": "serial_write", "text": STOP_KEY.decode() * 2}] * STOP_STEP_LATE)


def _is_device(addr):
    return addr.startswith("/")


def _open(addr, say):
    """A connection, or None after a message that does not name `addr`."""
    try:
        if _is_device(addr):
            return _Tty(addr)
        host, port = addr.rsplit(":", 1)
        return socket.create_connection((host, int(port)), timeout=10)
    except (OSError, ValueError, AttributeError) as e:
        say("cannot reach the console: %s" % (getattr(e, "strerror", None) or type(e).__name__))
        return None


def _stderr(msg):
    print(msg, file=sys.stderr, flush=True)


def probe(addr):
    s = _open(addr, lambda m: _stderr("probe: " + m))
    if s is None:
        return 3
    if _is_device(addr):
        s.close()
        return 0
    s.settimeout(1.5)
    try:
        data = s.recv(256)
    except socket.timeout:
        return 0
    except OSError as e:
        _stderr("probe: connection failed: %s" % (e.strerror or type(e).__name__))
        return 5
    finally:
        s.close()
    if b"busy" in data:
        _stderr("probe: busy (another client holds the console)")
        return 4
    if not data:
        _stderr("probe: accepted and closed at once")
        return 5
    return 0


def _clean(b):
    return b.replace(b"\r", b"").replace(b"\0", b"").decode("utf-8", "replace")


def _echo_text(b):
    """What U-Boot echoed, as text: CR, NUL and backspace-erase removed."""
    out = bytearray()
    for c in b.replace(b"\r", b"").replace(b"\0", b""):
        if c == 8:
            if out:
                out.pop()
        else:
            out.append(c)
    return out.decode("utf-8", "replace").replace(" \x08", "")


class _Sink:
    """RAW gets the bytes, STAMPED every completed line with its time."""

    def __init__(self, raw_path, st_path):
        self.raw = open(raw_path, "ab")
        self.st = open(st_path, "a", encoding="utf-8")
        self.part = b""

    def feed(self, chunk, now):
        self.raw.write(chunk)
        self.raw.flush()
        self.part += chunk
        while b"\n" in self.part:
            line, self.part = self.part.split(b"\n", 1)
            self.st.write("%.3f %s\n" % (now, _clean(line)))
        self.st.flush()

    def close(self):
        if self.part:
            self.st.write("%.3f %s\n" % (time.time(), _clean(self.part)))
        self.raw.close()
        self.st.close()


class _Term(Exception):
    pass


def _flag_term(d):
    """SIGTERM and SIGINT stop drive d at its next read (none of its bytes lost)."""
    def on_term(signum, frame):
        d.term_pending = True
    signal.signal(signal.SIGTERM, on_term)
    signal.signal(signal.SIGINT, on_term)


def _term_exit():
    def on_term(signum, frame):
        raise _Term()
    signal.signal(signal.SIGTERM, on_term)
    signal.signal(signal.SIGINT, on_term)


def _recv(s, t):
    """Bytes (b"" after t seconds of none), or None when the console closed."""
    # never 0: a socket with timeout 0 is non-blocking and "nothing yet" would read as an error
    s.settimeout(max(t, 0.001))
    try:
        d = s.recv(4096)
    except (socket.timeout, BlockingIOError):
        return b""
    except OSError:
        return None
    return d if d else None


def capture(addr, raw_path, st_path, log=None):
    say = log or _stderr
    s = _open(addr, say)
    if s is None:
        return 4
    sink = _Sink(raw_path, st_path)
    _term_exit()
    first = True
    try:
        while True:
            d = _recv(s, 1.0)
            if d is None:
                say("the console closed")
                return 4 if first else 0
            if first and d and b"busy" in d and len(d) < 80:
                say("busy (another client holds the console)")
                return 4
            if d:
                first = False
                sink.feed(d, time.time())
    except _Term:
        return 0
    finally:
        sink.close()
        s.close()


class _Drive:
    """The one-shot's steps over an open console; every byte read is sunk."""

    def __init__(self, s, sink, lines, size, md5, ev, bounds=None):
        self.s, self.sink, self.ev = s, sink, ev
        self.lines, self.size, self.md5 = lines, int(size), md5
        self.buf = b""
        self.closed = False
        self.check = check_line     # the lines this drive may type
        self.acc = None             # an answer's bytes, uncapped (answer)
        self.prompt_seen = False
        self.keys_sent = False      # a stop key went out: U-Boot may be held
        self.reset_typed = False
        self.results = []
        self.term_pending = False   # _flag_term: a SIGTERM/SIGINT that read() raises

        b = dict(key_period=KEY_PERIOD, key_bound=KEY_BOUND, wait_start=WAIT_START_BOUND,
                 quiet=QUIET, quiet_bound=QUIET_BOUND, stop_bound=STOP_BOUND,
                 echo_bound=ECHO_BOUND, next_bound=NEXT_BOUND, reset_bound=RESET_BOUND,
                 chunk_gap=CHUNK_GAP)
        b.update(bounds or {})
        self.b = b

    def read(self, t):
        d = _recv(self.s, t)
        if d is None:
            self.closed = True
            return b""
        if d:
            self.sink.feed(d, time.time())
            self.buf = (self.buf + d)[-65536:]
            if self.acc is not None:
                self.acc += d
        if self.term_pending:
            # raised here, after the bytes were sunk: a raise from the handler
            # itself could drop a chunk already received
            self.term_pending = False
            raise _Term()
        return d

    def until(self, rx, bound, mark=0):
        """The match of rx in what came after mark within bound seconds, else None."""
        end = time.time() + bound
        while True:
            m = rx.search(self.buf, mark)
            if m:
                return m
            left = end - time.time()
            if left <= 0 or self.closed:
                return None
            self.read(min(left, 0.2))

    def quiet(self):
        """True once nothing came for `quiet` seconds, False after quiet_bound."""
        end = time.time() + self.b["quiet_bound"]
        last = time.time()
        while time.time() < end and not self.closed:
            if self.read(0.1):
                last = time.time()
            elif time.time() - last >= self.b["quiet"]:
                return True
        return False

    def at_prompt(self):
        return self.buf.replace(b"\x1b[0m", b"").endswith(PROMPT)

    def send(self, data):
        self.s.sendall(data)

    def type_line(self, line):
        """True when the line was echoed as typed and its line ending sent."""
        why = self.check(line)
        if why:
            self.ev("not typed (%s): %s" % (why, line))
            return False
        data = line.encode("ascii")
        for attempt in range(1, ECHO_TRIES + 1):
            self.buf = b""
            for i in range(0, len(data), CHUNK):
                self.send(data[i:i + CHUNK])
                time.sleep(self.b["chunk_gap"])
                self.read(0)
            end = time.time() + self.b["echo_bound"]
            while _echo_text(self.buf) != line and time.time() < end and not self.closed:
                self.read(0.1)
            got = _echo_text(self.buf)
            if got == line:
                self.buf = b""
                self.send(b"\r")
                self.ev("typed: %s" % line)
                return True
            self.ev("echo %d/%d differs: got '%s'" % (attempt, ECHO_TRIES, got))
            # erase what U-Boot holds of the line (a backspace at an empty line does nothing)
            erase = b"\x08" * (len(data) + 8)
            for i in range(0, len(erase), CHUNK):
                self.send(erase[i:i + CHUNK])
                time.sleep(self.b["chunk_gap"])
            self.quiet()
        return False

    def run_line(self, line, bound):
        """The line's output up to the next prompt, or None."""
        if not self.type_line(line):
            return None
        m = self.until(re.compile(re.escape(PROMPT) + rb"$"), bound)
        if m is None:
            self.ev("no prompt %d s after: %s" % (bound, line))
            return None
        return _clean(self.buf)

    def reset(self, why, prompt=True, menu_key=True):
        """The timeout path: "reset" typed; when nothing resets, the menu's Reboot key.

        prompt False: no prompt was seen (the menu, or Linux already), so no
        echo is waited for and nothing is erased: the line once, paced.
        menu_key False: nothing is typed after "reset" (the prompt was
        reached: "1" there is no key of the menu)."""
        self.ev("reset: %s" % why)
        if not (prompt and self.type_line(RESET_LINE)):
            self.buf = b""
            for c in RESET_LINE.encode() + b"\r":
                self.send(bytes([c]))
                time.sleep(self.b["chunk_gap"])
            self.ev("typed without its echo: %s" % RESET_LINE)
        self.reset_typed = True
        rx = re.compile(SPL_RX.pattern + rb"|resetting|" + KERNEL_RX.pattern)
        if self.until(rx, self.b["reset_bound"]):
            self.ev("the board resets")
            return
        if not menu_key:
            self.ev("NO RESET SEEN after the typed reset; nothing more is typed: the board may be at "
                    "U-Boot's prompt, which has no watchdog")
            return
        self.buf = b""
        self.send(MENU_REBOOT)
        self.ev("no reset seen: the menu's Reboot key '1' sent; nothing more is typed")
        if self.until(rx, self.b["reset_bound"]):
            self.ev("the board resets")
        else:
            self.ev("NO RESET SEEN: the board may be at U-Boot's prompt, which has no watchdog")

    def stop_autoboot(self):
        """'prompt', 'linux' (autoboot ran on) or 'none'."""
        m = self.until(re.compile(re.escape(ENV_LINE)), self.b["wait_start"])
        if m is None:
            self.ev("no '%s' line within %d s: nothing typed" % (ENV_LINE.decode(), self.b["wait_start"]))
            return "never"
        mark = m.end()
        self.ev("'%s' seen: sending the stop key" % ENV_LINE.decode())
        t0 = time.time()
        keys = 0
        hit = None
        while time.time() - t0 < self.b["key_bound"] and not self.closed:
            self.send(STOP_KEY)
            self.keys_sent = True
            keys += 1
            self.read(self.b["key_period"])
            hit = re.search(re.escape(HIT_LINE) + rb"|" + re.escape(PROMPT) + rb"$", self.buf[mark:])
            if hit or KERNEL_RX.search(self.buf, mark):
                break
        self.ev("%d stop key(s) sent in %.2f s%s" % (keys, time.time() - t0, "" if hit else " (no 'Hit key' line)"))
        for attempt in range(MENU_TRIES + 1):
            self.quiet()
            if KERNEL_RX.search(self.buf, mark):
                self.ev("autoboot was not stopped: Linux starts")
                return "linux"
            if self.at_prompt():
                self.ev("prompt %.2f s after the first key" % (time.time() - t0))
                return "prompt"
            if attempt == MENU_TRIES or time.time() - t0 > self.b["stop_bound"]:
                break
            self.send(MENU_EXIT)
            self.ev("quiet without a prompt: the menu's exit key '0' sent")
            self.until(re.compile(re.escape(PROMPT) + rb"$"), 5.0)
        return "none"

    def run(self):
        """0 go typed; 2 refused (reset typed); 3 autoboot not stopped; 5 no prompt."""
        load, md5sum, go = self.lines
        st = self.stop_autoboot()
        if st == "never":
            return 5
        if st == "linux":
            return 3
        if st != "prompt":
            self.reset("no prompt after the stop key and the menu's exit key", prompt=False)
            return 5
        out = self.run_line(load, self.b["next_bound"])
        m = READ_RX.search(out or "")
        if m is None or int(m.group(1)) != self.size:
            self.reset("ext4load did not read %d bytes (%s)" % (self.size, m.group(0) if m else "no 'bytes read' line"))
            return 2
        self.ev("loaded %d bytes" % self.size)
        out = self.run_line(md5sum, self.b["next_bound"])
        m = MD5_RX.search(out or "")
        if m is None or m.group(1) != self.md5:
            self.reset("the md5 at the prompt is %s, the host's %s" % (m.group(1) if m else "absent", self.md5))
            return 2
        self.ev("md5 equal: %s" % self.md5)
        if not self.type_line(go):
            self.reset("the go line could not be typed")
            return 2
        self.ev("go")
        return 0

    def answer(self, line):
        """(the answer's text, None), or (None, why) when it did not end in a prompt."""
        if not self.type_line(line):
            return None, "not typed (refused, or its echo differed %d times)" % ECHO_TRIES
        self.acc = bytearray()
        bound = self.b["next_bound"]
        end = time.time() + bound
        prx = re.compile(re.escape(PROMPT) + rb"$")
        try:
            while True:
                if self.until(prx, max(end - time.time(), 0)) is None:
                    return None, "no prompt %d s after it" % bound
                # a "=> " at the end of a chunk inside the answer is no prompt:
                # the output must also have gone quiet there
                self.quiet()
                if self.at_prompt():
                    break
                if time.time() >= end or self.closed:
                    return None, "no prompt %d s after it" % bound
            text = _clean(bytes(self.acc))
        finally:
            self.acc = None
        text = re.sub(r"(\x1b\[0m)?=> $", "", text)
        return (text[1:] if text.startswith("\n") else text), None

    def run_reads(self, seq=READS):
        """[(line, status, text)] and the rc (as "reads"); "reset" ends every path past the prompt."""
        self.results = results = [(ln, "not_reached", None) for ln in seq]
        st = self.stop_autoboot()
        if st == "never":
            return results, 5
        if st == "linux":
            return results, 3
        if st != "prompt":
            self.reset("no prompt after the stop key and the menu's exit key", prompt=False)
            return results, 5
        self.prompt_seen = True
        why = None
        for i, ln in enumerate(seq):
            refused = self.check(ln)
            if refused:
                results[i] = (ln, "refused", None)
                why = "'%s' %s" % (ln, refused)
                break
            text, bad = self.answer(ln)
            if bad:
                results[i] = (ln, "no_answer", None)
                why = "'%s': %s" % (ln, bad)
                break
            results[i] = (ln, "answered", text)
            self.ev("answered: %s (%d bytes)" % (ln, len(text)))
        self.reset_at_prompt(why or "the reads are over")
        return results, (2 if why else 0)

    def reset_at_prompt(self, why):
        """reset, nothing after it: echoed when the prompt is back, else sent once (a command still runs)."""
        if not self.at_prompt():
            self.quiet()
        self.reset(why, prompt=self.at_prompt(), menu_key=False)


def oneshot(con, raw_path, st_path, path, size, md5, log=None, bounds=None, **kw):
    say = log or _stderr

    def ev(msg):
        say("ok3572-typed: %.3f %s" % (time.time(), msg))
    try:
        lines = oneshot_lines(path, size, md5, **kw)
    except ValueError as e:
        say("refused: %s" % e)
        return 2
    s = _open(con, say)
    if s is None:
        return 4
    sink = _Sink(raw_path, st_path)
    _term_exit()
    try:
        d = _Drive(s, sink, lines, size, md5, ev, bounds)
        d.read(1.0)
        if b"busy" in d.buf and len(d.buf) < 80:
            ev("busy (another client holds the console)")
            return 4
        ev("capturing; waiting for '%s'" % ENV_LINE.decode())
        rc = d.run()
        ev("typing over (rc %d); capturing until killed" % rc)
        while not d.closed:
            d.read(1.0)
        ev("the console closed")
        return rc
    except _Term:
        return 0
    finally:
        sink.close()
        s.close()


def _slug(line):
    return re.sub(r"[^A-Za-z0-9]+", "_", line).strip("_") or "line"


def write_reads(outdir, results, reset_typed, foreign=()):
    """Each answer as uboot-read-<n>-<command>.txt and uboot-reads.txt; the verdict."""
    out = []
    want = list(READS)
    for i, (ln, st, text) in enumerate(results, 1):
        name = "uboot-read-%d-%s.txt" % (i, _slug(ln))
        if text is not None:
            with open(os.path.join(outdir, name), "w", encoding="utf-8") as f:
                f.write(text)
            out.append("ok3572-reads: %s: %s, %d bytes, %s" % (ln, st, len(text.encode()), name))
        else:
            out.append("ok3572-reads: %s: %s" % (ln, st))
    for ln in foreign:
        out.append("ok3572-reads: foreign line typed at the prompt: %s" % ln)
    if foreign:
        verdict = "foreign"
    elif [ln for ln, st, _ in results if st == "answered"] == want and reset_typed:
        verdict = "answered"
    else:
        verdict = "incomplete"
    out.append("ok3572-reads: verdict=%s reset=%s" % (verdict, "typed" if reset_typed else "absent"))
    with open(os.path.join(outdir, READS_SUMMARY), "w", encoding="utf-8") as f:
        f.write("\n".join(out) + "\n")
    return verdict


def _typed(text):
    """A typed line as the console shows it: backspace-erase undone, ends stripped."""
    out = []
    for c in text:
        if c == "\x08":
            if out:
                out.pop()
        else:
            out.append(c)
    return "".join(out).strip()


PROMPT_LINE_RX = re.compile(r"^(?:\x1b\[0m)?=> ?(.*)$")


def reads_split(lines):
    """(results, reset_typed, foreign) of a console log's prompt session."""
    got = {}
    foreign = []
    reset = False
    cur, buf = None, []
    for _, t in lines:
        m = PROMPT_LINE_RX.match(t)
        if not m:
            if cur is not None:
                buf.append(t)
            continue
        if cur is not None:
            got[cur] = ("answered", "".join(x + "\n" for x in buf))
            cur = None
        ln = _typed(m.group(1))
        if not ln:
            continue
        if ln == RESET_LINE:
            reset = True
            break
        if ln in READS and ln not in got:
            cur, buf = ln, []
        elif ln not in READS:
            foreign.append(ln)
    if cur is not None:
        got[cur] = ("no_answer", None)
    results = [(ln,) + got.get(ln, ("not_reached", None)) for ln in READS]
    return results, reset, foreign


def reads(con, raw_path, st_path, outdir, log=None, bounds=None):
    say = log or _stderr

    def ev(msg):
        say("ok3572-reads: %.3f %s" % (time.time(), msg))
    if not os.path.isdir(outdir):
        say("reads: %s is not a directory" % outdir)
        return 2
    s = _open(con, say)
    if s is None:
        return 4
    sink = _Sink(raw_path, st_path)
    d = _Drive(s, sink, None, 0, None, ev, bounds)
    d.check = check_read
    _flag_term(d)
    try:
        d.read(1.0)
        if b"busy" in d.buf and len(d.buf) < 80:
            ev("busy (another client holds the console)")
            return 4
        ev("capturing; waiting for '%s'" % ENV_LINE.decode())
        try:
            rc = reads_drive(d, outdir)
        except _Term:
            ev("stopped during the session (reset typed: %s)" % ("yes" if d.reset_typed else "no"))
            return 2
        ev("typing over (rc %d); capturing until killed" % rc)
        while not d.closed:
            d.read(1.0)
        ev("the console closed")
        return rc
    except _Term:
        return 0
    finally:
        sink.close()
        s.close()


def reads_drive(d, outdir, seq=READS):
    """run_reads and its files; a stop (SIGTERM, an error) past the prompt still types reset."""
    try:
        _, rc = d.run_reads(seq)
    except (_Term, OSError) as e:
        if (d.prompt_seen or d.keys_sent) and not d.reset_typed:
            signal.signal(signal.SIGTERM, signal.SIG_IGN)
            signal.signal(signal.SIGINT, signal.SIG_IGN)
            try:
                why = "stopped (%s) %s" % (type(e).__name__, "at the prompt" if d.prompt_seen else "after the stop key")
                if d.prompt_seen:
                    d.reset_at_prompt(why)
                else:
                    d.reset(why, prompt=False)
            except OSError:
                d.ev("the reset could not be sent: the board may be at U-Boot's prompt")
            _flag_term(d)
        write_reads(outdir, d.results or [(ln, "not_reached", None) for ln in seq], d.reset_typed)
        if isinstance(e, _Term):
            raise
        return 2
    write_reads(outdir, d.results, d.reset_typed)
    return rc


# ---------------------------------------------------------------- the scan

def read_lines(path):
    """[(time or None, text)] of a stamped log, or of a raw one."""
    out = []
    with open(path, "rb") as f:
        for row in f.read().split(b"\n"):
            t = _clean(row)
            m = STAMP.match(t)
            out.append((float(m.group(1)), m.group(2)) if m else (None, t))
    return out


def scan(lines, end_re=None, image=None, chained=False):
    """{'phases': [...], 'verdict': str, 'back': bool, 'cycles': int}

    image: the image's console as the board's Linux kept it in pstore
    (--image), given only after ssh answered from a new boot: its lines
    stand for everything after LOG's go line, and the cycle after them
    is the one in which Linux came back.
    chained: a row of a chain (the next cycle is the next row's): the
    image's end line is the row's end; no Linux needs to follow it."""
    end_rx = re.compile(end_re) if end_re else None
    via_ssh = False
    if image is not None:
        go_at = next((i for i, (_, t) in enumerate(lines) if PHASE_RX[6][1].search(t)), None)
        if go_at is not None:
            lines = lines[:go_at + 1] + image
            via_ssh = True
    ev = []          # (index, phase)
    for i, (_, text) in enumerate(lines):
        for name, rx in PHASE_RX:
            if rx.search(text):
                ev.append((i, name))
        if end_rx and end_rx.search(text):
            ev.append((i, "result"))
    seen = {p for _, p in ev}
    # a cycle starts at the SPL's banner; a log without one counts U-Boot's own
    cyc_phase = "spl" if "spl" in seen else "uboot"

    def first(phase, after=-1):
        for i, p in ev:
            if p == phase and i > after:
                return i
        return None

    go = first("go")
    refused = first("refused")
    stopped = first("stopped")
    back = False
    if via_ssh:
        # Linux came back after the image (ssh from a new boot): a cycle
        # after the image's last line
        ev.append((len(lines), cyc_phase))
        ev.append((len(lines), "linux"))
        back = True
    elif go is not None or refused is not None:
        ours = go if go is not None else refused
        nxt = first(cyc_phase, ours)
        back = nxt is not None and first("linux", nxt) is not None
    elif stopped is None:
        ub = first(cyc_phase)
        back = ub is not None and first("linux", ub) is not None
    if "uboot" not in seen and "spl" not in seen:
        verdict = "not_started"
    elif stopped is None:
        verdict = "no_prompt"
    elif go is None:
        verdict = "refused" if refused is not None else "no_go"
    else:
        end = first("image_end", go)
        nxt = first(cyc_phase, go)
        armed = first("armed", go)
        if end is not None and (nxt is None or end < nxt):
            if not back and not chained:
                verdict = "hang"
            elif armed is None or armed > end:
                verdict = "not_armed"
            elif end_rx and (first("result", go) is None or first("result", go) > end):
                verdict = "no_result"
            else:
                verdict = "done"
        elif nxt is not None:
            verdict = "watchdog_reset"
        else:
            verdict = "hang"
    return {"phases": [p for p in ALL_PHASES if p in seen], "verdict": verdict, "back": back,
            "cycles": sum(1 for _, p in ev if p == cyc_phase)}


def image_lines(path):
    """[(None, text)] of the image's console from pstore, or None when the
    file is not the image's: its first line must be the board glue's first
    line after the UART console's init (IMAGE_FIRST), else it is the console
    of a Linux boot (the image never ran, or stopped before the copy)."""
    with open(path, "rb") as f:
        rows = [(None, _clean(r)) for r in f.read().split(b"\n")]
    return rows if rows and rows[0][1].startswith(IMAGE_FIRST) else None


def scan_main(args):
    back = "--back" in args
    chained = "--chained" in args
    end_re = image = None
    if "--end-re" in args:
        i = args.index("--end-re")
        end_re = args[i + 1]
        args = args[:i] + args[i + 2:]
    if "--image" in args:
        i = args.index("--image")
        image = args[i + 1]
        args = args[:i] + args[i + 2:]
    args = [a for a in args if a not in ("--back", "--chained")]
    if len(args) != 1:
        _stderr("usage: scan LOG [--end-re RE] [--image FILE] [--back | --chained]")
        return 2
    try:
        img = image_lines(image) if image else None
        if image and img is None:
            _stderr("scan: %s is not the image's console (its first line is not %r): left out"
                    % (image, IMAGE_FIRST))
        res = scan(read_lines(args[0]), end_re, img, chained)
    except (OSError, re.error) as e:
        _stderr("scan: %s" % e)
        return 2
    if back:
        return 0 if res["back"] else 1
    print("ok3572-scan: verdict=%s phases=%s cycles=%d back=%d"
          % (res["verdict"], ",".join(res["phases"]) or "none", res["cycles"], int(res["back"])))
    return 0 if res["verdict"] == "done" else 1


# ---------------------------------------------------------------- the self-test

BOOT_HEAD = ["DDR b283e6d845-dirty", "U-Boot SPL v5 (Jun 03 2026 - 17:21:06 +0800)", "Trying to boot from MMC1",
             "NOTICE:  BL31: v2.3", "", "U-Boot v5 (Jun 03 2026 - 17:21:06 +0800)", "", "Model: Forlinx OK3572-C",
             "DRAM:  4 GiB", "MMC:   mmc@2a330000: 0", "Loading Environment from MMC... OK"]
LINUX_TAIL = ["Starting kernel ...", "", "[    0.000000] Booting Linux on physical CPU 0x0000000000 [0x410fd034]",
              "[    0.000000] Linux version 6.12.58 (build) #1 SMP"]
IMAGE_LINES = ["OK3572:A1 EL1, MMU off: arming WDT0", "OK3572:A2 WDT0 refusal 00000000 CR 00000001",
               "*** Booting Zephyr OS build v4.3.0 ***", "OK3572:B console up (uart0 through the ns16550 driver)",
               "yakogl-wdt: ok3572_c WDT0 armed at boot; top 13; lifetime_s 60; load 0x60000000",
               "board: watchdog armed", "ok3572_hello: build abc1234", "ok3572_hello: PASS: counted 10 s in 10001 ms"]
END_LINE = "ok3572_c: ok3572_hello done: PSCI SYSTEM_RESET at 10020 ms (10 feeds)"


class _FakeBoard:
    """The board's console over a socketpair: one boot cycle after another.

    mode: ok | md5 (a wrong md5) | missing (no file) | nostop (the keys are
    ignored) | drop (the first typed line loses a byte once) | stuck (the
    menu never gives a prompt and "1" reboots) | wdt (the image never ends:
    a new cycle without an end line) | nomenu (the prompt without a menu) |
    readhang (printenv's answer never ends in a prompt) | term (SIGTERM to
    this process when printenv is typed). READ_ANSWERS answer the reads.
    """

    def __init__(self, mode, size, md5):
        self.mode, self.size, self.md5 = mode, size, md5
        self.host, self.board = socket.socketpair()
        self.typed = []
        self.keys = b""
        self.keys_at_reset = None
        self.no_prompt = False
        self.dropped = False
        self.stop = threading.Event()
        self.t = threading.Thread(target=self.run, daemon=True)

    def out(self, text, gap=0.002):
        try:
            self.board.sendall(text.encode())
        except OSError:
            self.stop.set()
        time.sleep(gap)

    def lines(self, ls):
        for ln in ls:
            self.out(ln + "\r\n")

    def recv(self, t):
        r, _, _ = select.select([self.board], [], [], t)
        if not r:
            return b""
        try:
            return self.board.recv(256)
        except OSError:
            self.stop.set()
            return b""

    def linux(self):
        self.lines(LINUX_TAIL)
        while not self.stop.is_set():
            d = self.recv(0.05)
            if d:
                self.keys += d      # the root shell on the console sees what is typed late

    def read_line(self):
        """A typed line (echoed as U-Boot does), or None when the test ends."""
        line = b""
        while not self.stop.is_set():
            for c in self.recv(0.05):
                c = bytes([c])
                if c == b"\r":
                    self.out("\r\n")
                    return line.decode()
                if c == b"\x08":
                    if line:
                        line = line[:-1]
                        self.out("\x08 \x08")
                    continue
                if self.mode == "drop" and not self.dropped and len(line) == 5:
                    self.dropped = True
                    continue
                line += c
                self.out(c.decode("latin-1"), 0)
        return None

    def cycle(self, first):
        self.lines(BOOT_HEAD)
        got = b""
        end = time.time() + 0.3
        while time.time() < end:
            got += self.recv(0.02)
        self.keys += got
        self.out("Hit key to stop autoboot('SPACE'):  0 \r\n")
        if not first or self.mode == "nostop" or b" " not in got:
            return self.linux()
        if self.mode != "nomenu":
            self.lines(["", "---------------------------------------------", "0: Exit to console", "1: Reboot",
                        "2: Display type", "3: csi type", "---------------------------------------------"])
            while not self.stop.is_set():
                d = self.recv(0.05)
                self.keys += d
                if b"1" in d:
                    self.out("resetting ...\r\n")
                    return self.cycle(False)
                if b"0" in d and self.mode != "stuck":
                    break
        while not self.stop.is_set():
            if not self.no_prompt:
                self.out("=> ", 0)
            self.no_prompt = False
            line = self.read_line()
            if line is None:
                return None
            self.typed.append(line)
            w = line.split()
            if not w:
                continue
            if line in READ_ANSWERS:
                if line == "printenv" and self.mode == "term":
                    os.kill(os.getpid(), signal.SIGTERM)
                    continue
                for part in READ_ANSWERS[line]:
                    self.out(part, 0.05 if part.endswith("=> ") else 0.002)
                if line == "printenv" and self.mode == "readhang":
                    self.no_prompt = True
                continue
            if w[0] == "ext4load":
                if self.mode == "missing":
                    self.out("** File not found %s **\r\n" % w[-1])
                else:
                    self.out("%d bytes read in 11 ms (4.2 MiB/s)\r\n" % self.size)
            elif w[0] == "md5sum":
                md5 = "0" * 32 if self.mode == "md5" else self.md5
                a, n = int(w[1], 16), int(w[2], 16)
                self.out("md5 for %08x ... %08x ==> %s\r\n" % (a, a + n - 1, md5))
            elif w[0] == "go":
                self.out("## Starting application at 0x%08X ...\r\n" % int(w[1], 16))
                self.lines(IMAGE_LINES)
                if self.mode != "wdt":
                    self.lines([END_LINE])
                return self.cycle(False)
            elif w[0] == "reset":
                self.keys_at_reset = len(self.keys)
                self.out("resetting ...\r\n")
                return self.cycle(False)
            else:
                self.out("Unknown command '%s' - try 'help'\r\n" % w[0])
        return None

    def run(self):
        self.lines(["# reboot", "The system is going down NOW!", "[  99.0] reboot: Restarting system"])
        self.cycle(True)


READ_ANSWERS = {
    "version": ["U-Boot 2017.09-g0000000 (Jun 03 2026 - 17:21:06 +0800)\r\n", "\r\n",
                "aarch64-linux-gcc (GCC) 10.3.1\r\n"],
    "coninfo": ["List of available devices:\r\n", "serial@2ad40000 00000007 IO stdin stdout stderr\r\n"],
    # a "=> " that ends a chunk inside the answer, then more of it: no prompt
    "help": ["?         - alias for 'help'\r\n", "bdinfo    - print Board Info structure\r\nexample => ",
             "not a prompt\r\n", "version   - print monitor, compiler and linker version\r\n"],
    "bdinfo": ["arch_number = 0x00000000\r\n", "DRAM bank   = 0x00000000\r\n", "IP addr     = <NULL>\r\n"],
    "printenv": ["bootcmd=boot_android ${devtype} ${devnum};run distro_bootcmd;\r\n", "bootdelay=0\r\n", "\r\n",
                 "Environment size: 1234/32764 bytes\r\n"],
    "mmc list": ["mmc@2a330000: 0 (eMMC)\r\n"],
    "mmc part": ["\r\n", "Partition Map for MMC device 0  --   Partition Type: EFI\r\n", "\r\n",
                 "Part\tStart LBA\tEnd LBA\t\tName\r\n", "  8\t0x00f00000\t0x01ffffff\t\"userdata\"\r\n"],
}


def _answer_text(line):
    return "".join(READ_ANSWERS[line]).replace("\r", "")


FAST = dict(key_period=0.01, key_bound=2.0, wait_start=5.0, quiet=0.15, quiet_bound=1.5, stop_bound=3.0,
            echo_bound=1.0, next_bound=3.0, reset_bound=1.0, chunk_gap=0.001)


def _drive_fake(mode, tmp):
    size, md5 = 45256, hashlib.md5(b"image").hexdigest()
    fake = _FakeBoard(mode, size, md5)
    raw, st = os.path.join(tmp, mode + ".raw"), os.path.join(tmp, mode + ".ts")
    events = []
    sink = _Sink(raw, st)
    lines = oneshot_lines("/yakogl/once-t.bin", size, md5)
    d = _Drive(fake.host, sink, lines, size, md5, events.append, FAST)
    fake.t.start()
    rc = d.run()
    end = time.time() + 3.0
    while time.time() < end and not KERNEL_RX.search(d.buf):
        d.read(0.1)
    d.read(0.2)
    fake.stop.set()
    fake.t.join(2.0)
    sink.close()
    fake.host.close()
    fake.board.close()
    return rc, fake, events, scan(read_lines(st))


def _drive_reads(mode, tmp, seq=READS):
    """A reads session on the fake board: (rc or 'term', fake, events, scan, outdir, console.ts)."""
    fake = _FakeBoard(mode, 1, "0" * 32)
    name = "reads-%s-%d" % (mode, len(seq))
    outdir = os.path.join(tmp, name)
    os.mkdir(outdir)
    raw, st = os.path.join(tmp, name + ".raw"), os.path.join(tmp, name + ".ts")
    events = []
    sink = _Sink(raw, st)
    d = _Drive(fake.host, sink, None, 0, None, events.append, FAST)
    d.check = check_read
    old = (signal.getsignal(signal.SIGTERM), signal.getsignal(signal.SIGINT))
    if mode == "term":
        _flag_term(d)
    fake.t.start()
    try:
        rc = reads_drive(d, outdir, seq)
    except _Term:
        rc = "term"
    finally:
        signal.signal(signal.SIGTERM, old[0])
        signal.signal(signal.SIGINT, old[1])
    end = time.time() + 3.0
    while time.time() < end and not KERNEL_RX.search(d.buf):
        d.read(0.1)
    d.read(0.2)
    fake.stop.set()
    fake.t.join(2.0)
    sink.close()
    fake.host.close()
    fake.board.close()
    return rc, fake, events, scan(read_lines(st)), outdir, st


def _read_file(path):
    try:
        with open(path, encoding="utf-8") as f:
            return f.read()
    except OSError:
        return None


def _reads_tests(check):
    for ln in READS + ("reset",):
        check("reads: allowed: %s" % ln, check_read(ln) is None)
    for ln in ("setenv bootdelay 3", "saveenv", "env print", "env save", "env default -a", "mw 0x60000000 0",
               "mmc write 0x60000000 0 1", "mmc erase 0 1", "erase all", "fastboot usb 0", "ums 0 mmc 0",
               "rockusb 0 mmc 0", "mmc dev 1", "mmc", "printenv; saveenv", "version ", " version", "help env",
               "boot", "run bootcmd", "go 0x60000000", "ext4load mmc 0:8 0x60000000 /a", "reset -w", "", None):
        check("reads: refused: %r" % ln, check_read(ln) is not None)
    check("reads: oneshot's allowlist unchanged: the reads are not oneshot lines",
          all(check_line(ln) is not None for ln in READS))
    all_typed = list(READS) + ["reset"]
    with tempfile.TemporaryDirectory() as tmp:
        cases = [
            # (mode, seq, rc, typed lines, verdict, the session ended by reset at the prompt)
            ("ok", READS, 0, all_typed, "answered"),
            ("nomenu", READS, 0, all_typed, "answered"),
            ("drop", READS, 0, all_typed, "answered"),
            ("readhang", READS, 2, ["version", "coninfo", "help", "bdinfo", "printenv", "reset"], "incomplete"),
            ("ok", ("version", "saveenv", "printenv"), 2, ["version", "reset"], "incomplete"),
            ("term", READS, "term", ["version", "coninfo", "help", "bdinfo", "printenv", "reset"], "incomplete"),
        ]
        for mode, seq, rc_w, typed_w, v_w in cases:
            rc, fake, events, res, outdir, st = _drive_reads(mode, tmp, seq)
            label = "reads %s%s" % (mode, "" if seq == READS else " (%s)" % ", ".join(seq))
            summary = _read_file(os.path.join(outdir, READS_SUMMARY)) or ""
            why = "rc %s typed %s events %s summary %r" % (rc, fake.typed, events, summary)
            check("%s: rc %s, the lines typed %s" % (label, rc_w, typed_w), rc == rc_w and fake.typed == typed_w, why)
            check("%s: reset is the last thing typed: no line and no key after it" % label,
                  fake.typed[-1:] == ["reset"] and fake.keys_at_reset is not None and
                  fake.keys[fake.keys_at_reset:] == b"", repr(fake.keys) + " " + why)
            check("%s: only the reads and reset reached the prompt; only spaces and '0' before it" % label,
                  all(check_read(t) is None for t in fake.typed) and re.sub(rb"[ 0]", b"", fake.keys) == b"",
                  repr(fake.keys) + " " + why)
            check("%s: uboot-reads.txt says verdict=%s reset=typed" % (label, v_w),
                  ("ok3572-reads: verdict=%s reset=typed\n" % v_w) in summary, summary)
            if mode != "readhang":
                # (a command that never gave its prompt back: reset is not on a "=> " line)
                check("%s: the scan: refused (reset typed), Linux back from a new cycle" % label,
                      res["verdict"] == "refused" and res["back"], str(res))
            if mode in ("readhang", "term"):
                check("%s: reset sent once, without waiting for an echo (no prompt) or echoed at once" % label,
                      not any("differs" in e for e in events), str(events))
            answered = [ln for ln in typed_w if ln != "reset" and not (mode in ("readhang", "term") and ln == "printenv")]
            check("%s: each answered read's file holds what U-Boot printed up to its prompt" % label,
                  all(_read_file(os.path.join(outdir, "uboot-read-%d-%s.txt" % (seq.index(ln) + 1, _slug(ln))))
                      == _answer_text(ln) for ln in answered),
                  str({ln: _read_file(os.path.join(outdir, "uboot-read-%d-%s.txt" % (seq.index(ln) + 1, _slug(ln))))
                       for ln in answered}))
            if mode == "readhang":
                check("reads readhang: printenv no_answer, mmc list and mmc part not reached",
                      "ok3572-reads: printenv: no_answer\n" in summary and "ok3572-reads: mmc part: not_reached\n" in summary,
                      summary)
            if seq != READS:
                check("reads (saveenv in the list): refused before a byte of it was sent, printenv not reached",
                      "ok3572-reads: saveenv: refused\n" in summary and "ok3572-reads: printenv: not_reached\n" in summary
                      and b"saveenv" not in open(st, "rb").read(), summary)
            if mode == "ok" and seq == READS:
                # the file mode: the same files from the console log alone
                results, reset, foreign = reads_split(read_lines(st))
                split = os.path.join(tmp, "split")
                os.mkdir(split)
                v = write_reads(split, results, reset, foreign)
                same = sorted(os.listdir(split)) == sorted(os.listdir(outdir)) and all(
                    _read_file(os.path.join(split, f)) == _read_file(os.path.join(outdir, f)) for f in os.listdir(outdir))
                check("reads-split of the session's console: verdict answered, the same files", v == "answered" and same,
                      "%s %s %s" % (v, os.listdir(split), _read_file(os.path.join(split, READS_SUMMARY))))
        for mode, rc_w in (("nostop", 3), ("stuck", 5)):
            rc, fake, events, res, outdir, st = _drive_reads(mode, tmp)
            summary = _read_file(os.path.join(outdir, READS_SUMMARY)) or ""
            check("reads %s: rc %d, no line typed at a prompt, verdict incomplete" % (mode, rc_w),
                  rc == rc_w and fake.typed == [] and "verdict=incomplete" in summary, "rc %s typed %s" % (rc, fake.typed))
            if mode == "stuck":
                check("reads stuck (no prompt): reset typed, then the menu's Reboot '1', as the oneshot",
                      b"reset\r" in fake.keys and fake.keys.endswith(b"1"), repr(fake.keys))
        tx = [(None, t) for t in ["=> version", "U-Boot 2017.09", "=> setenv bootdelay 3", "=> printenv", "a=b",
                                  "=> reset", "resetting ..."]]
        results, reset, foreign = reads_split(tx)
        d = os.path.join(tmp, "foreign")
        os.mkdir(d)
        check("reads-split: a line not of the reads typed at the prompt: verdict foreign, named",
              write_reads(d, results, reset, foreign) == "foreign" and
              "foreign line typed at the prompt: setenv bootdelay 3" in _read_file(os.path.join(d, READS_SUMMARY)))
        results, reset, foreign = reads_split([(None, t) for t in ["=> version", "U-Boot 2017.09", "=> reset"]])
        check("reads-split: one read answered and reset: incomplete, the rest not_reached",
              reset and results[0] == ("version", "answered", "U-Boot 2017.09\n") and
              all(r[1] == "not_reached" for r in results[1:]), str(results))
        results, reset, foreign = reads_split([(None, t) for t in ["=> version", "U-Boot 2017.09", "=> coninfo", "List"]])
        check("reads-split: no reset typed and an answer without its prompt: reset absent, coninfo no_answer",
              not reset and results[1] == ("coninfo", "no_answer", None), str(results))
        check("cli: reads-lines prints the reads, reset last", main(["x", "reads-lines"]) == 0)
        check("cli: reads-check refuses saveenv, takes printenv",
              main(["x", "reads-check", "saveenv"]) == 2 and main(["x", "reads-check", "printenv", "mmc part"]) == 0)
        with contextlib.redirect_stderr(io.StringIO()):
            rc = main(["x", "reads", "127.0.0.1:1", tmp + "/r", tmp + "/s", tmp, "setenv"])
        check("cli: reads with free text from the caller: usage, rc 2", rc == 2)
        check("cli: reads on a console that refuses: rc 4, nothing typed",
              main(["x", "reads", "127.0.0.1:1", tmp + "/r", tmp + "/s", tmp]) == 4)


def self_test():
    fails = []

    def check(name, ok, why=""):
        if not ok:
            fails.append(name)
        print("%s %s%s" % ("ok  " if ok else "FAIL", name, (": %s" % why) if (why and not ok) else ""))

    good = oneshot_lines("/yakogl/once-a_b-1.bin", 45256, "0" * 32)
    check("lines: ext4load from mmc 0:8, md5sum of the size in hex, go, at 0x60000000",
          good == ("ext4load mmc 0:8 0x60000000 /yakogl/once-a_b-1.bin", "md5sum 0x60000000 0xb0c8", "go 0x60000000"),
          str(good))
    for ln in good + ("reset",):
        check("check: allowed: %s" % ln, check_line(ln) is None)
    for ln in ("saveenv", "env save", "setenv bootcmd reset", "reset; saveenv", "reset -w", "go 0x60000000 x",
               "mmc write 0x60000000 0 1", "ext4write mmc 0:8 0x60000000 /a 1", "ext4load mmc 0:8 0x60000000 /a/../b",
               "ext4load mmc 0:8 0x60000000 /a; saveenv", "rbrom", "download", "rockusb 0 mmc 0", "fastboot usb 0",
               "ums 0 mmc 0", "mw 0x60000000 0", "boot", "run bootcmd", "md5sum 0x60000000 0x10; reset", "", "go",
               "\x02", "reset\r", "ext4load mmc 0:8 0x60000000 /a b"):
        check("check: refused: %r" % ln, check_line(ln) is not None)
    for bad, why in ((dict(size=0), "size 0"), (dict(size=0x10000001), "past the window"),
                     (dict(md5="X" * 32), "md5"), (dict(path="/a b"), "path"), (dict(path="a"), "relative path"),
                     (dict(addr="0x6000000g"), "addr"), (dict(part="0"), "part")):
        a = dict(path="/yakogl/a.bin", size=10, md5="0" * 32)
        a.update(bad)
        try:
            oneshot_lines(**a)
            check("lines: refused: %s" % why, False)
        except ValueError:
            check("lines: refused: %s" % why, True)
    check("echo: backspace-erase is undone", _echo_text(b"go 0x6\x08 \x0860000000") == "go 0x60000000")
    _reads_tests(check)

    with tempfile.TemporaryDirectory() as tmp:
        want = {
            # mode: (rc, verdict, back, last typed line)
            "ok": (0, "done", True, "go 0x60000000"),
            "nomenu": (0, "done", True, "go 0x60000000"),
            "drop": (0, "done", True, "go 0x60000000"),
            "wdt": (0, "watchdog_reset", True, "go 0x60000000"),
            "md5": (2, "refused", True, "reset"),
            "missing": (2, "refused", True, "reset"),
            "nostop": (3, "no_prompt", True, None),
            "stuck": (5, "no_prompt", True, None),
        }
        for mode, (rc_w, v_w, back_w, last_w) in want.items():
            rc, fake, events, res = _drive_fake(mode, tmp)
            last = fake.typed[-1] if fake.typed else None
            why = "rc %s verdict %s back %s typed %s events %s" % (rc, res["verdict"], res["back"], fake.typed, events)
            check("fake %s: rc %d, verdict %s, back %s, last line %s" % (mode, rc_w, v_w, back_w, last_w),
                  rc == rc_w and res["verdict"] == v_w and res["back"] == back_w and last == last_w, why)
            check("fake %s: every typed line is an allowed one" % mode,
                  all(check_line(t) is None for t in fake.typed), str(fake.typed))
            check("fake %s: only spaces, the menu keys and the allowed lines reached the board" % mode,
                  re.sub(rb"[ 01]|reset\r", b"", fake.keys) == b"" and b"\x02" not in fake.keys, repr(fake.keys))
            if mode == "ok":
                check("fake ok: the lines in order: ext4load, md5sum, go", fake.typed == list(good[:0]) + [
                    "ext4load mmc 0:8 0x60000000 /yakogl/once-t.bin", "md5sum 0x60000000 0xb0c8", "go 0x60000000"],
                    str(fake.typed))
                check("fake ok: phases to the image's end and Linux",
                      res["phases"] == ["spl", "uboot", "stopped", "loaded", "md5", "go", "image", "armed",
                                        "image_end", "linux"], str(res["phases"]))
            if mode == "drop":
                check("fake drop: the wrong echo was seen and the line typed again",
                      any("echo 1/" in e for e in events) and fake.typed[0].startswith("ext4load mmc 0:8"), str(events))
            if mode == "stuck":
                check("fake stuck: reset typed, then the menu's '1'", b"reset\r" in fake.keys and fake.keys.endswith(b"1"),
                      repr(fake.keys))
            if mode in ("md5", "missing"):
                check("fake %s: no go" % mode, not any(t.startswith("go") for t in fake.typed))

    with tempfile.TemporaryDirectory() as tmp:
        rc = main(["x", "oneshot", "127.0.0.1:1", tmp + "/raw", tmp + "/ts", "/yakogl/a.bin", "10", "0" * 32,
                   "--part", "0:8", "--addr", "0x60000000", "--window", "0x10000000"])
        check("cli: oneshot with every option on a console that refuses: rc 4, nothing typed", rc == 4, str(rc))
        rc = main(["x", "oneshot", "127.0.0.1:1", tmp + "/raw", tmp + "/ts", "/yakogl/a.bin", "10", "0" * 32,
                   "--window", "0x8"])
        check("cli: oneshot of a file past the window: rc 2", rc == 2, str(rc))
        check("cli: lines prints the four lines", main(["x", "lines", "/yakogl/a.bin", "10", "0" * 32, "--addr", "0x60000000"]) == 0)

    def sc(text, end_re=None):
        return scan([(None, t) for t in text.split("\n")], end_re)

    head = "\n".join(BOOT_HEAD)
    run = head + "\n=> go 0x60000000\n## Starting application at 0x60000000 ...\n" + "\n".join(IMAGE_LINES)
    tail = "\n" + head + "\n" + "\n".join(LINUX_TAIL)
    check("scan: empty log: not_started", sc("")["verdict"] == "not_started")
    check("scan: go, end, no new cycle yet: hang, not back",
          sc(run + "\n" + END_LINE)["verdict"] == "hang" and not sc(run + "\n" + END_LINE)["back"])
    check("scan: done", sc(run + "\n" + END_LINE + tail)["verdict"] == "done")
    check("scan --chained: go, the marker, the end line and nothing after it: done",
          scan([(None, t) for t in (run + "\n" + END_LINE).split("\n")], chained=True)["verdict"] == "done")
    check("scan --chained: go and no end line: hang; a new cycle without one: watchdog_reset",
          scan([(None, t) for t in run.split("\n")], chained=True)["verdict"] == "hang" and
          scan([(None, t) for t in (run + "\n" + head).split("\n")], chained=True)["verdict"] == "watchdog_reset")
    check("scan: --end-re absent: no_result; present: done",
          sc(run + "\n" + END_LINE + tail, "^nothing: ")["verdict"] == "no_result" and
          sc(run + "\n" + END_LINE + tail, "^ok3572_hello: PASS")["verdict"] == "done")
    check("scan: no marker: not_armed",
          sc((run + "\n" + END_LINE + tail).replace("yakogl-wdt: ok3572_c WDT0 armed at boot", "x"))["verdict"] == "not_armed")
    check("scan: a new cycle without an end line: watchdog_reset, back", sc(run + tail)["verdict"] == "watchdog_reset" and
          sc(run + tail)["back"])
    check("scan: go and silence: hang", sc(run)["verdict"] == "hang")
    check("scan: Linux of the same cycle is not back", not sc(head + "\n" + "\n".join(LINUX_TAIL) + "\n=> reset")["back"])

    # --image: the image's console from pstore, after ssh answered from a new boot
    pst = "\n".join(IMAGE_LINES[3:]) + "\n"   # from "OK3572:B console up" on, as the copy starts
    upto_go = run.split("## Starting application")[0] + "## Starting application at 0x60000000 ...\nOK3572:A1 EL1, MMU off: arming WDT0"

    def sci(log, img, end_re=None):
        return scan([(None, t) for t in log.split("\n")], end_re, [(None, t) for t in img.split("\n")])

    check("scan --image: the UART to go, the image's end in pstore: done, back",
          sci(upto_go, pst + END_LINE)["verdict"] == "done" and sci(upto_go, pst + END_LINE)["back"])
    check("scan --image: --end-re's line is read from the image's console",
          sci(upto_go, pst + END_LINE, "^ok3572_hello: PASS")["verdict"] == "done" and
          sci(upto_go, pst + END_LINE, "^nothing: ")["verdict"] == "no_result")
    check("scan --image: no end line in pstore: watchdog_reset",
          sci(upto_go, pst)["verdict"] == "watchdog_reset")
    check("scan --image: no marker in pstore: not_armed",
          sci(upto_go, (pst + END_LINE).replace("yakogl-wdt: ok3572_c WDT0 armed at boot", "x"))["verdict"] == "not_armed")
    check("scan --image: a log without go ignores the image (no_go)",
          sci(head + "\n=> ", pst + END_LINE)["verdict"] == "no_go")
    with tempfile.TemporaryDirectory() as tmp:
        with open(tmp + "/img", "wb") as f:
            f.write((pst + END_LINE + "\n").encode())
        with open(tmp + "/linux", "wb") as f:
            f.write(b"[    1.777642] Booting Linux on physical CPU 0x0000000000\n" + (pst + END_LINE).encode())
        check("image_lines: the image's copy is read", image_lines(tmp + "/img") is not None)
        check("image_lines: a Linux console (first line not the image's) is refused", image_lines(tmp + "/linux") is None)
    return 1 if fails else 0


def follow(path, raw_path, st_path, log=None):
    say = log or _stderr
    try:
        f = open(path, "rb")
        f.seek(0, os.SEEK_END)
    except OSError as e:
        say("follow: cannot read the console file (%s)" % e.strerror)
        return 4
    sink = _Sink(raw_path, st_path)
    _term_exit()
    try:
        while True:
            d = f.read(65536)
            if d:
                sink.feed(d, time.time())
            else:
                time.sleep(0.2)
    except _Term:
        d = f.read()
        if d:
            sink.feed(d, time.time())
        return 0
    finally:
        sink.close()
        f.close()


def _opts(args):
    kw = {}
    rest = []
    i = 0
    while i < len(args):
        if args[i] in ("--part", "--addr", "--window") and i + 1 < len(args):
            kw[args[i][2:]] = args[i + 1]
            i += 2
        else:
            rest.append(args[i])
            i += 1
    return rest, kw


def main(argv):
    if len(argv) >= 2 and argv[1] == "--self-test":
        return self_test()
    if len(argv) < 2:
        _stderr(__doc__)
        return 2
    cmd, args = argv[1], argv[2:]
    if cmd == "scan":
        return scan_main(args)
    if cmd == "check":
        rc = 0
        for ln in args:
            why = check_line(ln)
            if why:
                _stderr("check: %s: %s" % (why, ln))
                rc = 2
        return rc if args else 2
    if cmd == "reads-lines" and not args:
        for ln in READS + (RESET_LINE,):
            print(ln)
        return 0
    if cmd == "reads-check":
        rc = 0
        for ln in args:
            why = check_read(ln)
            if why:
                _stderr("reads-check: %s: %s" % (why, ln))
                rc = 2
        return rc if args else 2
    if cmd == "reads-split" and len(args) == 2:
        try:
            results, reset, foreign = reads_split(read_lines(args[0]))
            v = write_reads(args[1], results, reset, foreign)
        except OSError as e:
            _stderr("reads-split: %s" % e)
            return 2
        print("ok3572-reads: verdict=%s" % v)
        return 0 if v == "answered" else 1
    if cmd == "reads" and len(args) == 4:
        return reads(*args)
    if cmd == "stop-step" and not args:
        import json
        print(json.dumps(stop_step()))
        return 0
    if cmd == "probe" and len(args) == 1:
        return probe(args[0])
    if cmd == "capture" and len(args) == 3:
        return capture(*args)
    if cmd == "follow" and len(args) == 3:
        return follow(*args)
    rest, kw = _opts(args)
    if cmd == "lines" and len(rest) == 3:
        try:
            for ln in oneshot_lines(*rest, **kw) + (RESET_LINE,):
                print(ln)
        except ValueError as e:
            _stderr("lines: refused: %s" % e)
            return 2
        return 0
    if cmd == "oneshot" and len(rest) == 6:
        return oneshot(rest[0], rest[1], rest[2], rest[3], rest[4], rest[5], **kw)
    _stderr(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
