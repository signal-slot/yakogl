#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""A U-Boot prompt session on the Armadillo-X2, over its TCP serial bridge.

The board is the Atmark Techno Armadillo-X2 (i.MX 8M Plus, U-Boot
2020.04-at30, Armadillo Base OS); what its U-Boot has is in
docs/notes/x2-uboot-boot.md. The tool stops the autoboot, types a list of
read-only commands, and always leaves the prompt again: with `boot`
(Armadillo Base OS starts as if nobody had stopped it), or, in the mode the
runner work uses later, with a started image.

    x2_uboot_console.py session RECORD_DIR [options] [COMMAND...]
        Connects to the console, optionally reboots the board, watches for
        "Hit any key to stop autoboot", stops it (a space every KEY_PERIOD s;
        Ctrl-C as well when the prompt has not come CTRLC_AFTER s after the
        line), confirms the prompt ("=>" at the start of a line's end), types
        each COMMAND once and waits for the prompt between them, then types
        `boot` and watches for "Starting kernel".
          --file LIST     commands from LIST, one per line ('#' lines and
                          empty lines are skipped), before the COMMANDs
          --reboot        `reboot` through ssh as root on BOARD_HOST, once the
                          console is open (without it: wait for a boot that
                          somebody else starts)
          --start FILE --size N [--crc32 HEX] [--part D:P] [--addr 0xADDR]
                          end with a started image and not with `boot`: after
                          the COMMANDs, `load mmc D:P ADDR FILE`; when U-Boot
                          read N bytes (and `crc32 ADDR N` gives HEX, if
                          given) `dcache off; icache off; go ADDR`, and the
                          capture runs until the kernel starts again (the
                          image's watchdog reset) or --run-bound. A load that
                          does not match ends with `boot`. Defaults: 2:5,
                          0x60000000 (docs/notes/x2-uboot-boot.md)
          --wait S        how long to wait for the autoboot line (300)
          --cmd-bound S   how long one command may take to the prompt (30)
          --tail S        how long to capture after the kernel started (20)
          --run-bound S   --start: how long the image may run (600)
          --commit SHA    the commit the record names (default: git's HEAD)
    x2_uboot_console.py check [--file LIST] [COMMAND...]
        Exit 0 when every command may be typed, 2 (and why on stderr) if not.
        Opens nothing.

Where the board is comes from the environment and is never written anywhere:
BOARD_UART is host:port of the console bridge (a device path works as well),
BOARD_HOST the board's Linux for --reboot (host or root@BOARD; the X2 logs in
as root). The ssh call checks the host key (StrictHostKeyChecking=yes,
UpdateHostKeys=no, as tools/board-stm32mp2.sh); X2_KNOWN_HOSTS names a
known_hosts file of its own.

What may be typed. Every command passes check_command() before the console
is opened, before the ssh call, and again right before its bytes are sent;
one refused command and nothing is sent at all. A command is one line of
plain words (no ';', '&', '|', '$', quote, backslash or redirection: one
command per line, nothing expanded), its first word is one of READ_ONLY
written in full (U-Boot's abbreviations are refused), and its arguments fit
that command's read-only form:

    version | bdinfo | coninfo            no argument
    help [COMMAND...]                     U-Boot's own help text
    printenv [-a] [NAME...] | env print [-a] [NAME...]
    mmc list | mmc info | mmc part        no argument
    mmc dev [N]                           selects the device; a third word
                                          (a hardware partition: the boot
                                          areas) is refused
    ls | ext4ls | fatls  mmc N[:P] [/DIR] (`ls` is the generic command, the
                                          one that reads btrfs on this board)
    md[.b|.w|.l|.q] 0xADDR [COUNT]        COUNT in hex, at most MD_MAX_COUNT
    iminfo [0xADDR]

Everything else is refused: setenv, saveenv, editenv, env set/save/delete/..,
mmc write/erase/swrite/partconf/bootbus/rst-function/.., fuse, mw, nm, mm,
cp, i2c, bootcount, ums, fastboot, dfu, run, reset, boot and go as a COMMAND,
and any word that is not on the list. `boot` and the --start lines are typed
by the tool itself and by nothing else.

Leaving the prompt. Once the prompt was seen the session ends with `boot`
whatever happened in between (a refused echo, a command without a prompt,
SIGTERM, an error of the tool): Ctrl-C drops what is on the line, then
`boot`, echo checked; after ECHO_TRIES wrong echoes it is typed blind. When
the autoboot line came, no kernel started and no prompt was recognised, the
board may sit at a prompt this tool cannot read: Ctrl-C and `boot` are typed
blind then as well (at a Linux login that is a wrong user name, no more).
After every `boot`, blind or not, the tool reads the console until the kernel
line comes (or KERNEL_BOUND, for a board that does not answer): the session
never ends with the board's answer to its last line unread.
The tool never sends a CR of its own: at U-Boot's prompt an empty line
repeats the last command.

The record. RECORD_DIR (records/x2/<YYYYMMDD-HHMM>-uboot-prompt-<sha8>/ by
convention; records/ is gitignored) must not hold files yet. The session
writes README.md (first line "commit: <40 hex>"; it says the session ran on
the Armadillo-X2), commands.txt, transcript.txt (each command and what
U-Boot answered), console.log, console.stamped ("<unix time> <line>") and
events.log, and then redacts the directory with tools/cts/console-redact.py
and replaces what BOARD_UART and BOARD_HOST name. The file UNREDACTED is
there from the first console byte until that has succeeded.

Exit codes: 0 every command ran and the session ended as asked (the kernel
started after `boot`; with --start, the image was started and the kernel came
back). 2 usage, or a command refused. 3 the environment or the record
directory is not usable. 4 the console is busy or unreachable. 5 no prompt:
the board booted on its own, or no boot came within --wait; nothing was
typed. 6 a command did not run (the echo or its prompt); `boot` was typed.
7 the end did not show: no kernel line after `boot`, or the image did not
come back; or no prompt was recognised and `boot` was typed blind (the
verdict says whether the kernel started then). 8 the session ran but the
record could not be redacted.
"""
import importlib.util
import os
import re
import signal
import subprocess
import sys
import threading
import time

PROMPT_TEXT = "u-boot=> "          # CONFIG_SYS_PROMPT of armadillo_x2.h (from the source)
PROMPT_RX = re.compile(r"^[A-Za-z0-9 _-]{0,24}=>\s*$")   # what counts as the prompt: a line's end
STOP_KEY = b" "                    # any key stops the autoboot; a space runs nothing
CTRL_C = b"\x03"
KEY_PERIOD = 0.05
CTRLC_AFTER = 1.0      # "Hit any key" came and no prompt this long after: Ctrl-C as well
CTRLC_PERIOD = 0.25
MISS_WINDOW = 8.0      # "Hit any key" came (bootdelay 2), neither prompt nor kernel this long after
BUSY_WINDOW = 1.0      # a bridge that is held says so at once
QUIET = 0.5            # the console is this long silent before a line is typed
QUIET_BOUND = 5.0
ECHO_BOUND = 5.0
INTERRUPT_BOUND = 3.0  # Ctrl-C sent: its prompt is waited for this long
ECHO_TRIES = 3
KERNEL_BOUND = 90.0    # `boot` typed: "Starting kernel" must come by then
CHUNK, CHUNK_GAP = 16, 0.015
LINE_MAX = 500         # well inside U-Boot's CONFIG_SYS_CBSIZE (2048)
MD_MAX_COUNT = 0x100

DEF_PART = "2:5"               # the eMMC's app partition (btrfs), /var/tmp is its /tmp
DEF_ADDR = "0x60000000"        # where the kexec variant links
BOOT_LINE = "boot"

START_RX = re.compile(rb"U-Boot 20\d\d\.\d+|Hit any key to stop autoboot")
HIT = b"Hit any key to stop autoboot"
KERNEL_RX = re.compile(rb"Starting kernel \.\.\.|Linux version \d")
READ_RX = re.compile(r"(?m)^(\d+) bytes read in ")
CRC_RX = re.compile(r"(?mi)^crc32 for [0-9a-f]+ \.\.\. [0-9a-f]+ ==> ([0-9a-f]{8})\s*$")

_here = os.path.dirname(os.path.abspath(__file__))
_root = os.path.dirname(_here)
REDACT = os.path.join(_here, "cts", "console-redact.py")
SSH_OPTS = ["-o", "StrictHostKeyChecking=yes", "-o", "UpdateHostKeys=no",
            "-o", "ConnectTimeout=10", "-o", "BatchMode=yes"]


def _load_imx95():
    """The Verdin iMX95 console tool, for the console code the two share."""
    spec = importlib.util.spec_from_file_location(
        "imx95_uboot_console", os.path.join(_here, "imx95_uboot_console.py"))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


_v95 = _load_imx95()
_open = _v95._open              # host:port or a device; its message never names the address
_recv = _v95._recv
_clean = _v95._clean
_echo_text = _v95._echo_text
_Sink = _v95._Sink


# ---------------------------------------------------------------- the command check

_NAME = r"[A-Za-z_][A-Za-z0-9_.#]*"
_HEX = r"(?:0x)?[0-9a-fA-F]{1,16}"
_DIR = r"/[A-Za-z0-9._/-]*"
_NONE = re.compile(r"")
# first word -> what the rest of the line (single spaces) must match in full
READ_ONLY = {
    "version": _NONE,
    "bdinfo": _NONE,
    "coninfo": _NONE,
    "help": re.compile(r"(?:[a-z0-9_.?]+(?: [a-z0-9_.?]+)*)?"),
    "printenv": re.compile(r"(?:-a)?(?:(?:^| )%s)*" % _NAME),
    "ls": re.compile(r"mmc [0-3](?::[0-9a-f]{1,2})?(?: %s)?" % _DIR),
    "ext4ls": re.compile(r"mmc [0-3](?::[0-9a-f]{1,2})?(?: %s)?" % _DIR),
    "fatls": re.compile(r"mmc [0-3](?::[0-9a-f]{1,2})?(?: %s)?" % _DIR),
    "iminfo": re.compile(r"(?:%s)?" % _HEX),
}
for _w in ("md", "md.b", "md.w", "md.l", "md.q"):
    READ_ONLY[_w] = re.compile(r"(%s)(?: (%s))?" % (_HEX, _HEX))
# two-word commands: (first, second) -> the rest
READ_ONLY_SUB = {
    ("env", "print"): READ_ONLY["printenv"],
    ("mmc", "list"): _NONE,
    ("mmc", "info"): _NONE,
    ("mmc", "part"): _NONE,
    ("mmc", "dev"): re.compile(r"[0-3]?"),
}
# Why a command that is not on the list is refused, where there is more to
# say than "not on the list". Nothing here lets a command through.
_WRITES_ENV = "it changes or stores the U-Boot environment"
_WRITES_MEM = "it writes memory or a device register"
_WRITES_MMC = "it can write the eMMC or its boot configuration"
WHY = {
    "setenv": _WRITES_ENV, "saveenv": _WRITES_ENV, "editenv": _WRITES_ENV, "askenv": _WRITES_ENV,
    "env": "only `env print` reads; " + _WRITES_ENV,
    "mmc": "only `mmc list`, `mmc dev [N]`, `mmc info` and `mmc part` read; " + _WRITES_MMC,
    "fuse": "it can blow a one-time-programmable fuse",
    "i2c": "it can write a device on the bus (the PMIC is one)",
    "bootcount": "it writes the boot count",
    "ums": "it gives the eMMC to a USB host, which can write it",
    "fastboot": "it lets a USB host write the eMMC",
    "dfu": "it lets a USB host write the eMMC",
    "run": "an environment script can do anything (rollback writes the boot configuration)",
    "boot": "the tool types `boot` itself, once, at the end",
    "bootd": "the tool types `boot` itself, once, at the end",
    "go": "an image is started by --start alone",
    "reset": "the session ends with `boot`",
    "source": "a script can do anything",
    "gpt": _WRITES_MMC, "mmcinfo": "use `mmc info`",
    "ext4write": "a file system write", "fatwrite": "a file system write",
    "fatrm": "a file system write", "fatmkdir": "a file system write", "save": "a file system write",
    "load": "it writes the file into memory; --start loads the image",
    "ext4load": "it writes the file into memory", "fatload": "it writes the file into memory",
    "setexpr": _WRITES_ENV, "crc32": "with a third argument it writes memory; --start runs it",
    "gpio": "it can drive a pin", "pmic": "it can write the PMIC", "sf": "it can write the flash",
}
for _w in ("mw", "nm", "mm", "cp", "cmp", "mtest", "base", "loop", "bmode", "tftpboot", "dhcp",
           "loadb", "loady", "loads", "bootm", "booti", "bootz", "bootefi", "erase", "protect"):
    WHY.setdefault(_w, _WRITES_MEM if _w in ("mw", "nm", "mm", "cp", "mtest", "loop") else
                   "it is not a read: it changes memory, the network or what boots")


def check_command(line):
    """None if the line may be typed as a read-only command, else why not."""
    if not isinstance(line, str) or not line.strip():
        return "an empty line (at the prompt it repeats the last command)"
    if "\n" in line or "\r" in line:
        return "more than one line"
    if len(line) > LINE_MAX:
        return "longer than %d characters" % LINE_MAX
    if re.search(r"[^\x20-\x7e]", line):
        return "a control or non-ASCII character"
    m = re.search(r"[^A-Za-z0-9 _.:/#?-]", line)
    if m:
        return "the character %r (one plain command per line: no ';', '&', '|', '$', '=', quote or backslash)" % m.group(0)
    words = line.split()
    cmd, rest = words[0], words[1:]
    base = cmd.split(".", 1)[0]
    form = READ_ONLY.get(cmd)
    if form is None and rest and (cmd, rest[0]) in READ_ONLY_SUB:
        form, rest, cmd = READ_ONLY_SUB[(cmd, rest[0])], rest[1:], "%s %s" % (cmd, rest[0])
    if form is None:
        why = WHY.get(cmd) or WHY.get(base)
        if why:
            return "refused (%s): %s" % (" ".join(words[:2]) if cmd in ("env", "mmc") else cmd, why)
        return "refused (%s): not on the read-only list" % cmd
    m = form.fullmatch(" ".join(rest))
    if not m:
        return "refused (%s): its arguments are not the read-only form (see the tool's header)" % cmd
    if cmd.startswith("md") and m.group(2) and int(m.group(2), 16) > MD_MAX_COUNT:
        return "refused (%s): more than 0x%x objects" % (cmd, MD_MAX_COUNT)
    return None


def read_list(path):
    """The commands of a list file: '#' lines and empty lines skipped."""
    with open(path, encoding="utf-8") as f:
        return [ln.strip() for ln in f.read().split("\n") if ln.strip() and not ln.lstrip().startswith("#")]


def check_all(commands):
    """[(command, why)] for every command that may not be typed."""
    return [(c, why) for c in commands for why in [check_command(c)] if why]


# ---------------------------------------------------------------- the --start lines

def start_lines(path, size, part=DEF_PART, addr=DEF_ADDR, crc32=None):
    """(load, crc or None, go): the lines --start types. ValueError says why not."""
    if not re.fullmatch(r"/[A-Za-z0-9._/-]+", path or "") or "/../" in path + "/" or "//" in path:
        raise ValueError("--start FILE must be an absolute path of [A-Za-z0-9._/-], no '..'")
    if not isinstance(size, int) or not 0 < size <= 0x10000000:
        raise ValueError("--size must be the file's size in bytes, at most 256 MiB")
    if not re.fullmatch(r"[0-3]:[0-9a-f]{1,2}", part or ""):
        raise ValueError("--part must be D:P")
    if not re.fullmatch(r"0x[0-9a-fA-F]{1,9}", addr or ""):
        raise ValueError("--addr must be 0x hex")
    if crc32 is not None and not re.fullmatch(r"[0-9a-f]{8}", crc32):
        raise ValueError("--crc32 must be 8 lower-case hex digits")
    load = "load mmc %s %s %s" % (part, addr, path)
    crc = "crc32 %s 0x%x" % (addr, size) if crc32 is not None else None     # two arguments: nothing stored
    go = "dcache off; icache off; go %s" % addr
    return load, crc, go


# ---------------------------------------------------------------- the environment

def board_host(value):
    """The host of BOARD_HOST (host or root@BOARD), or ValueError. Never '-...':
    the word goes to ssh after "root@"."""
    user, _, host = (value or "").rpartition("@")
    if user not in ("", "root"):
        raise ValueError("BOARD_HOST names a user other than root (the X2 logs in as root)")
    if not re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9._:-]{0,252}", host):
        raise ValueError("BOARD_HOST is not set to a host name or address")
    return host


def ssh_reboot_argv(host, known_hosts=None):
    argv = ["ssh"] + SSH_OPTS
    if known_hosts:
        argv += ["-o", "UserKnownHostsFile=%s" % known_hosts, "-o", "GlobalKnownHostsFile=/dev/null"]
    return argv + ["root@" + host, "reboot"]


def head_commit():
    try:
        out = subprocess.run(["git", "-C", _root, "rev-parse", "HEAD"], capture_output=True, text=True,
                             timeout=30).stdout.strip()
    except (OSError, subprocess.SubprocessError):
        return None
    return out if re.fullmatch(r"[0-9a-f]{40}", out) else None


# ---------------------------------------------------------------- the session

class _Closed(Exception):
    """The console closed."""


class _Stop(Exception):
    """SIGTERM or SIGINT came."""


class Session:
    """One prompt session on an open console `s`. run() returns the exit code;
    self.results is [(command, status, output)]."""

    def __init__(self, s, sink, commands, ev, reboot=None, start=None, wait=300.0, cmd_bound=30.0,
                 tail=20.0, run_bound=600.0):
        self.s, self.sink, self.commands, self.ev = s, sink, list(commands), ev
        self.reboot, self.start = reboot, start
        self.wait, self.cmd_bound, self.tail, self.run_bound = wait, cmd_bound, tail, run_bound
        self.since = b""
        self.t_rx = time.time()
        self.at_prompt = False      # the prompt was seen: the session owes a `boot`
        self.left = False           # `boot` or `go` got its CR
        self.stop = False
        self.defer_stop = False     # while the stop keys go out: the phase ends first
        self.results = []
        self.verdict = "not run"
        # what may be typed besides the read-only commands: fixed here, before the first byte
        self.own = {BOOT_LINE} | ({start[k] for k in ("load", "crc", "go") if start.get(k)} if start else set())

    # -- the console

    def pump(self):
        if self.stop and not self.defer_stop:
            self.stop = False
            raise _Stop()
        if self.reboot:
            self.reboot.poll(self.ev)
        chunk, closed = _recv(self.s)
        if closed:
            raise _Closed()
        if chunk:
            now = time.time()
            self.sink.feed(chunk, now)
            self.since += chunk
            self.t_rx = now
        return chunk

    def until(self, pred, bound):
        """Pump until pred() is true (its value) or `bound` s passed (None)."""
        t_end = time.time() + bound
        while True:
            self.pump()
            v = pred()
            if v:
                return v
            if time.time() >= t_end:
                return None

    def prompt(self):
        """The console's last line is the prompt, with nothing typed after it."""
        return bool(PROMPT_RX.match(_echo_text(self.since).rsplit("\n", 1)[-1]))

    def busy(self):
        """True when the bridge says another client holds the console (ser2net's
        "busy" line) or closes at once, within its first second. Sends nothing."""
        try:
            self.until(lambda: len(self.since) > 256, BUSY_WINDOW)
        except _Closed:
            self.verdict = "the console closed at once; nothing sent"
            return True
        if b"busy" in self.since[:256] and not START_RX.search(self.since):
            self.verdict = "the console is busy (another client holds it); nothing sent"
            return True
        return False

    def quiet(self):
        t0 = time.time()
        self.until(lambda: time.time() - self.t_rx >= QUIET, QUIET_BOUND)
        return time.time() - t0

    def send(self, line):
        """The bytes of one line, without its CR. The last guard: nothing but a
        read-only command or one of the session's own lines."""
        if line not in self.own:
            why = check_command(line)
            if why:
                raise ValueError(why)
        b = line.encode("ascii")
        for i in range(0, len(b), CHUNK):
            self.s.sendall(b[i:i + CHUNK])
            time.sleep(CHUNK_GAP)

    def interrupt(self):
        """Ctrl-C, and read its answer. What the board says before that prompt
        belongs to what was on the line, not to what is typed next."""
        self.since = b""
        self.s.sendall(CTRL_C)
        self.until(self.prompt, INTERRUPT_BOUND)

    def type_line(self, line, blind_last=False):
        """Type `line`, check the echo, send CR. True once the CR went out.
        The echo is what the console ends with: the prompt itself holds "boot"."""
        for attempt in range(1, ECHO_TRIES + 1):
            self.quiet()
            self.since = b""
            self.send(line)
            if self.until(lambda: _echo_text(self.since).endswith(line), ECHO_BOUND):
                self.since = b""
                self.s.sendall(b"\r")
                return True
            self.ev("echo wrong or incomplete on attempt %d: %r; Ctrl-C" % (attempt, _echo_text(self.since)[-80:]))
            self.interrupt()
        if blind_last:
            self.quiet()
            self.since = b""
            self.send(line)
            self.s.sendall(b"\r")
            self.ev("%s typed without a checked echo" % line)
            return True
        return False

    # -- the phases

    def stop_autoboot(self):
        """True at the prompt. False: nothing but stop keys was sent."""
        if self.reboot:
            self.ev("console open: rebooting the board through ssh")
            self.reboot.start(self.ev)
        self.ev("waiting for U-Boot's autoboot line")
        m = self.until(lambda: START_RX.search(self.since), self.wait)
        if not m:
            self.verdict = "no boot output within %.0f s; nothing typed" % self.wait
            return False
        self.since = self.since[m.start():]     # what Linux printed before is not this boot's
        self.ev("U-Boot seen: a stop key every %.0f ms until the prompt" % (KEY_PERIOD * 1000))
        self.defer_stop = True
        try:
            return self._keys()
        finally:
            self.defer_stop = False

    def _keys(self):
        t_key = t_cc = 0.0
        t_hit, keys, ctrlcs, t0 = None, 0, 0, time.time()
        while True:
            self.pump()
            now = time.time()
            if t_hit is None and HIT in self.since:
                t_hit = now
            tail = self.since.split(HIT, 1)[1] if t_hit is not None else b""
            if t_hit is not None and self.prompt() and b"\n" in tail:
                self.at_prompt = True
                self.ev("prompt seen after %d key(s) and %d Ctrl-C: autoboot stopped" % (keys, ctrlcs))
                return True
            if KERNEL_RX.search(self.since):
                self.verdict = "the autoboot was not stopped: the kernel started; nothing typed"
                return False
            if t_hit is not None and now - t_hit > MISS_WINDOW:
                # stopped, perhaps, at a prompt this tool does not recognise
                self.ev("no prompt and no kernel %.0f s after the autoboot line: Ctrl-C and boot, blind" % MISS_WINDOW)
                self.s.sendall(CTRL_C)
                time.sleep(0.3)
                self.send(BOOT_LINE)
                self.s.sendall(b"\r")
                self.left = True
                self.verdict = "no prompt recognised after the autoboot line; boot typed blind"
                return False
            if t_hit is None and now - t0 > self.wait:
                self.verdict = "U-Boot's banner came but no autoboot line; nothing typed"
                return False
            if now - t_key >= KEY_PERIOD:
                self.s.sendall(STOP_KEY)
                t_key, keys = now, keys + 1
            if t_hit is not None and now - t_hit > CTRLC_AFTER and now - t_cc >= CTRLC_PERIOD:
                self.s.sendall(CTRL_C)
                t_cc, ctrlcs = now, ctrlcs + 1

    def command(self, line, bound=None):
        """Type one line and wait for the prompt. (status, output)."""
        if not self.type_line(line):
            return "echo", ""
        if not self.until(lambda: self.prompt() and time.time() - self.t_rx >= 0.1, bound or self.cmd_bound):
            return "no prompt", _clean(self.since)
        text = _echo_text(self.since)
        return "ok", text.rsplit("\n", 1)[0].lstrip("\n") if "\n" in text else ""

    def run_commands(self):
        for i, line in enumerate(self.commands):
            status, out = self.command(line)
            self.results.append((line, status, out))
            self.ev("command %d/%d: %s" % (i + 1, len(self.commands), status))
            if status != "ok":
                return False
        return True

    def start_image(self):
        """The --start lines. True once `go` got its CR."""
        load, crc, go = self.start["load"], self.start.get("crc"), self.start["go"]
        status, out = self.command(load, max(self.cmd_bound, 60.0))
        self.results.append((load, status, out))
        m = READ_RX.search(out)
        if status != "ok" or not m or int(m.group(1)) != self.start["size"]:
            self.ev("REFUSED: U-Boot did not read the %d bytes of the image (%s)" % (
                self.start["size"], "%s bytes read" % m.group(1) if m else status))
            return False
        if crc:
            status, out = self.command(crc)
            self.results.append((crc, status, out))
            m = CRC_RX.search(out)
            if status != "ok" or not m or m.group(1).lower() != self.start["crc32"]:
                self.ev("REFUSED: the crc32 at the prompt is not the host's")
                return False
        if not self.type_line(go):
            return False
        self.left = True
        self.results.append((go, "started", ""))
        self.ev("the image was started")
        return True

    def leave(self):
        """`boot`, from whatever state the prompt is in."""
        try:
            self.interrupt()                # drops a half line, ends a running command
            self.type_line(BOOT_LINE, blind_last=True)
            self.left = True
            self.ev("boot typed")
            return True
        except (_Closed, _Stop, OSError):
            return False

    def watch_kernel(self, bound):
        """After `boot` or `go`: read the console until the kernel line, then
        the tail. True when the kernel line came within `bound` s. A console
        that closes after the kernel line ends the tail: what was read stays
        the result."""
        try:
            back = self.until(lambda: KERNEL_RX.search(self.since), bound)
            if back:
                try:
                    self.until(lambda: False, self.tail)
                except _Closed:
                    self.ev("the console closed after the kernel line")
        except _Stop:
            back = None
        return bool(back)

    def run(self):
        try:
            return self._run()
        except _Closed:
            self.verdict = "the console closed"
            return 7 if self.at_prompt else 4
        except OSError as e:
            self.verdict = "console error: %s" % (e.strerror or type(e).__name__)
            return 7 if self.at_prompt else 4

    def _run(self):
        code, why = 0, None
        try:
            if not self.stop_autoboot():
                if not self.left:
                    return 5
                # `boot` went out blind: its answer is read like any other's
                back = self.watch_kernel(KERNEL_BOUND)
                self.verdict += ", the kernel started" if back else ", no kernel line"
                return 7
            if not self.run_commands():
                code, why = 6, "a command did not run"
            elif self.start:
                if not self.start_image():
                    code, why = 6, "the image was not started"
        except _Stop:
            code, why = 6, "stopped by a signal"
        except ValueError as e:
            code, why = 6, "a line was refused before sending: %s" % e
        finally:
            if self.at_prompt and not self.left:
                if not self.leave():
                    self.leave()                # a second signal or a hiccup: once more
        if not self.at_prompt:
            self.verdict = "%s before the prompt; nothing typed" % why
            return 5
        if not self.left:
            self.verdict = "%s; boot could not be typed" % (why or "the session ended")
            return 7
        started = self.start and code == 0
        back = self.watch_kernel(self.run_bound if started else KERNEL_BOUND)
        if code:
            self.verdict = "%s; boot typed, %s" % (why, "the kernel started" if back else "no kernel line")
        elif started:
            self.verdict = "image started; " + ("the kernel started again" if back else "the kernel did not come back")
        else:
            self.verdict = "every command ran; boot typed, " + ("the kernel started" if back else "no kernel line")
        return code or (0 if back else 7)


# ---------------------------------------------------------------- the record

RECORD_FILES = ("README.md", "commands.txt", "transcript.txt", "console.log", "console.stamped", "events.log")
MARK = "UNREDACTED"


def write_record(rec, commit, mode, commands, results, verdict, code):
    with open(os.path.join(rec, "transcript.txt"), "w") as f:
        for line, status, out in results:
            f.write("%s%s\n%s%s[%s]\n\n" % (PROMPT_TEXT, line, out, "\n" if out and not out.endswith("\n") else "", status))
    ran = {line: status for line, status, _ in results}
    with open(os.path.join(rec, "README.md"), "w") as f:
        f.write("commit: %s\n\n" % commit)
        f.write("# U-Boot prompt session on the Armadillo-X2\n\n")
        f.write("- board: Atmark Techno Armadillo-X2 (i.MX 8M Plus, GC7000UL); this session ran on the X2\n")
        f.write("- tool: tools/x2_uboot_console.py session (%s)\n" % mode)
        f.write("- date: %s UTC\n" % time.strftime("%Y-%m-%d %H:%M", time.gmtime()))
        f.write("- result: %s\n- exit code: %d\n\n" % (verdict, code))
        f.write("| command | status |\n|---|---|\n")
        for c in commands:
            f.write("| `%s` | %s |\n" % (c, ran.get(c, "not typed")))
        f.write("\nFiles: transcript.txt (each command and U-Boot's answer), console.log (the console,\n"
                "NUL bytes removed), console.stamped (its lines with the time), events.log (what the\n"
                "tool did), commands.txt. All of them went through tools/cts/console-redact.py.\n")


def redact_record(rec, secrets):
    """Redact every file of the record. True when it is done and checked."""
    try:
        for name in sorted(os.listdir(rec)):
            p = os.path.join(rec, name)
            if name == MARK or not os.path.isfile(p):
                continue
            with open(p, "rb") as f:
                data = f.read()
            new = data.replace(b"\0", b"")          # console-redact.py skips a file with a NUL byte
            for label, word in secrets:
                new = new.replace(word.encode(), label.encode())
            if new != data:
                with open(p, "wb") as f:
                    f.write(new)
        r = subprocess.run([sys.executable, "-I", REDACT, rec], capture_output=True, text=True, timeout=300)
        if r.returncode != 0:
            return False
        for name in os.listdir(rec):
            p = os.path.join(rec, name)
            if name == MARK or not os.path.isfile(p):
                continue
            with open(p, "rb") as f:
                data = f.read()
            if b"\0" in data or any(word.encode() in data for _, word in secrets):
                return False
            again = subprocess.run([sys.executable, "-I", REDACT, "-"], input=data, capture_output=True, timeout=300)
            if again.returncode != 0 or again.stdout != data:
                return False
    except (OSError, subprocess.SubprocessError):
        return False
    return True


def _secrets(env):
    """(label, literal) pairs the record must not hold: what the two variables name."""
    out = []
    uart = env.get("BOARD_UART") or ""
    if uart:
        out.append(("<BOARD_UART>", uart))
        if not uart.startswith("/") and ":" in uart:
            host = uart.rsplit(":", 1)[0]
            if len(host) >= 3:
                out.append(("<uart-bridge>", host))
    host = (env.get("BOARD_HOST") or "").rpartition("@")[2]
    if len(host) >= 3:
        out.append(("<BOARD_HOST>", host))
    return sorted(set(out), key=lambda x: -len(x[1]))


# ---------------------------------------------------------------- main

def _say(msg):
    print("x2_uboot_console: %s" % msg, file=sys.stderr, flush=True)


def _parse(args, flags, values):
    """(options, positionals) or None. Options stop at the first positional."""
    opts, i = {}, 0
    while i < len(args) and args[i].startswith("--"):
        a = args[i]
        if a in flags:
            opts[a] = True
            i += 1
        elif a in values and i + 1 < len(args):
            opts[a] = args[i + 1]
            i += 2
        else:
            return None
    return opts, args[i:]


def _commands(opts, rest):
    cmds = []
    if "--file" in opts:
        try:
            cmds += read_list(opts["--file"])
        except (OSError, UnicodeDecodeError) as e:
            _say("cannot read the command list: %s" % (getattr(e, "strerror", None) or type(e).__name__))
            return None
    return cmds + rest


def _refused(cmds):
    bad = check_all(cmds)
    for c, why in bad:
        _say("not typed: %r: %s" % (c, why))
    if bad:
        _say("%d of %d command(s) refused: nothing was opened and nothing was sent" % (len(bad), len(cmds)))
    return bool(bad)


def check_main(args):
    p = _parse(args, (), ("--file",))
    if p is None:
        print(__doc__, file=sys.stderr)
        return 2
    cmds = _commands(*p)
    if cmds is None or not cmds:
        _say("no command")
        return 2
    return 2 if _refused(cmds) else 0


def session_main(args, env=None):
    env = os.environ if env is None else env
    p = _parse(args[1:], ("--reboot",), ("--file", "--start", "--size", "--crc32", "--part", "--addr", "--wait",
                                         "--cmd-bound", "--tail", "--run-bound", "--commit"))
    if p is None or not args or args[0].startswith("-"):
        print(__doc__, file=sys.stderr)
        return 2
    rec, (opts, rest) = args[0], p
    cmds = _commands(opts, rest)
    if cmds is None:
        return 2
    # 1. everything that can be refused is refused here, before anything is opened
    if _refused(cmds):
        return 2
    start = None
    try:
        bounds = {k: float(opts.get("--" + k.replace("_", "-"), d)) for k, d in
                  (("wait", 300), ("cmd_bound", 30), ("tail", 20), ("run_bound", 600))}
        if any(not 0 <= v <= 86400 for v in bounds.values()):
            raise ValueError("a bound is out of range")
        if "--start" in opts:
            if "--size" not in opts:
                raise ValueError("--start needs --size")
            size = int(opts["--size"], 0)
            load, crc, go = start_lines(opts["--start"], size, opts.get("--part", DEF_PART),
                                        opts.get("--addr", DEF_ADDR), opts.get("--crc32"))
            start = {"load": load, "crc": crc, "go": go, "size": size, "crc32": opts.get("--crc32")}
        elif any(k in opts for k in ("--size", "--crc32", "--part", "--addr", "--run-bound")):
            raise ValueError("--size, --crc32, --part, --addr and --run-bound belong to --start")
        elif not cmds:
            raise ValueError("no command (and no --start)")
    except ValueError as e:
        _say("usage: %s" % e)
        return 2
    uart = env.get("BOARD_UART") or ""
    if not uart:
        _say("BOARD_UART is not set (host:port of the X2's console bridge; from the environment only)")
        return 3
    reboot = None
    if "--reboot" in opts:
        try:
            argv = ssh_reboot_argv(board_host(env.get("BOARD_HOST")), env.get("X2_KNOWN_HOSTS") or None)
        except ValueError as e:
            _say(str(e))
            return 3
        reboot = SshReboot(argv)
    commit = opts.get("--commit") or head_commit()
    if not re.fullmatch(r"[0-9a-f]{40}", commit or ""):
        _say("no commit for the record (git's HEAD could not be read; --commit takes 40 hex digits)")
        return 3
    try:
        os.makedirs(rec, exist_ok=True)
        if os.listdir(rec):
            _say("the record directory is not empty; a session never writes over a record")
            return 3
    except OSError as e:
        _say("cannot make the record directory: %s" % (e.strerror or type(e).__name__))
        return 3

    events = open(os.path.join(rec, "events.log"), "a", buffering=1)

    def ev(msg):
        line = "%.3f x2-console: %s" % (time.time(), msg)
        print(line, file=sys.stderr, flush=True)
        events.write(line + "\n")

    # 2. the console, before the reboot: a busy or dead bridge costs the board nothing
    mode = "--start" if start else "read-only commands, then boot"
    s = _open(uart, ev)
    if s is None:
        events.close()
        write_record(rec, commit, mode, cmds, [], "the console could not be reached; nothing sent", 4)
        return _finish(rec, env, 4)
    s.settimeout(0.02)
    with open(os.path.join(rec, MARK), "w") as f:
        f.write("this record was not redacted yet: do not copy it anywhere\n")
    with open(os.path.join(rec, "commands.txt"), "w") as f:
        f.write("".join(c + "\n" for c in cmds))
    sink = _Sink(os.path.join(rec, "console.log"), os.path.join(rec, "console.stamped"))
    sess = Session(s, sink, cmds, ev, reboot=reboot, start=start, **bounds)
    if threading.current_thread() is threading.main_thread():
        def on_signal(signum, frame):
            sess.stop = True
        signal.signal(signal.SIGTERM, on_signal)
        signal.signal(signal.SIGINT, on_signal)
    try:
        code = 4 if sess.busy() else sess.run()
        ev("result: %s (exit %d)" % (sess.verdict, code))
    finally:
        if reboot is not None:
            reboot.end()
        sink.close()
        s.close()
        events.close()
    write_record(rec, commit, mode, cmds, sess.results, sess.verdict, code)
    return _finish(rec, env, code)


class SshReboot:
    """`reboot` as root, beside the console loop (which must not wait for it).
    The exit status is reported, not judged: the board closes the connection
    as it goes down."""

    def __init__(self, argv):
        self.argv, self.p, self.t0 = argv, None, 0.0

    def start(self, ev):
        try:
            self.p = subprocess.Popen(self.argv, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                      stderr=subprocess.DEVNULL)
            self.t0 = time.time()
        except OSError as e:
            ev("ssh could not be run: %s" % (e.strerror or type(e).__name__))

    def poll(self, ev):
        if self.p is None:
            return
        rc = self.p.poll()
        if rc is None and time.time() - self.t0 > 60:
            self.p.kill()
            rc = self.p.wait()
            ev("ssh reboot did not return within 60 s: ended")
        elif rc is not None:
            ev("ssh reboot returned %d" % rc)
        if rc is not None:
            self.p = None

    def end(self):
        if self.p is not None and self.p.poll() is None:
            self.p.kill()
            self.p.wait()
        self.p = None


def _finish(rec, env, code):
    if redact_record(rec, _secrets(env)):
        try:
            os.unlink(os.path.join(rec, MARK))
        except OSError:
            pass
        return code
    _say("the record could not be redacted: it keeps its %s file; do not copy it anywhere" % MARK)
    return 8


def main(argv):
    if argv[:1] == ["session"]:
        return session_main(argv[1:])
    if argv[:1] == ["check"]:
        return check_main(argv[1:])
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
