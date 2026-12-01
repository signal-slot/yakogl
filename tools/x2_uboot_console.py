#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Read-only U-Boot prompt session on the Armadillo-X2 over its TCP serial bridge.

    x2_uboot_console.py --record DIR [--addr HOST:PORT] [--reboot]
                        [--cmd LINE]... [--file FILE] [--start 'go 0xADDR']
                        [--prompt-timeout 120] [--linux-wait 300]

The console address is HOST:PORT from --addr or the environment (BOARD_UART);
the ssh target of --reboot is BOARD_HOST (root). Neither is ever written to a
file. Modelled on tools/imx95_uboot_console.py and tools/mp2_uboot_console.py
(their autoboot-key and prompt structure), with its own small loop: the X2's
Atmark U-Boot (2020.04-at30) prompt is "=> ".

Steps: (1) every command is checked against the read-only allow-list; one
refusal ends the run (exit 2) before any byte is sent, the reboot included.
(2) with --reboot, "reboot" once over ssh (never retried). (3) from U-Boot's
banner or its autoboot line the tool sends a space, then alternating Ctrl-C and
space, until the prompt "=> " comes. (4) each command is typed once, in order.
(5) the session ALWAYS ends with "boot" (or, with --start, the one start line
"go 0xADDR" of an image; a later runner's mode). (6) it waits for Linux's
"login:" on the console.

Exit: 0 verdict=ok; 2 command refused / usage; 3 verdict=no-prompt (nothing
typed, waited for Linux); 4 verdict=needs-person (console unreachable, or Linux
not back within --linux-wait). The transcript, redacted with tools/cts/
console-redact.py, goes to DIR/transcript.txt, the verdict to DIR/verdict.txt.

Allow-list (read-only): version, printenv, help/?, bdinfo, coninfo, iminfo,
mmc list|dev|info|part, ls, ext4ls, fatls, btrfs ls|btrfsls, md[.b|.w|.l|.q].
No ';', '&', '|', '<', '>', '$', quotes, backquote, backslash or newline in a
command. Everything else is refused, including setenv, saveenv, env, editenv,
mmc write/erase/swrite/partconf/bootbus/rst-function, fuse, mw/nm/mm/cp, i2c,
bootcount, ums, fastboot, dfu and run.
"""
import argparse
import importlib.util
import os
import re
import select
import socket
import subprocess
import sys
import time

PROMPT = b"=> "
HIT_RX = re.compile(rb"Hit any key to stop autoboot|Autoboot in|U-Boot 20\d\d\.\d+")
LINUX_RX = re.compile(rb"login: ")
KEY_PERIOD = 0.05
CMD_BOUND = 30.0
QUIET = 0.3

_ARG = re.compile(r"^[A-Za-z0-9_.:/#@+=-]+$")
_MMC_SUB = {"list", "dev", "info", "part"}
_BAD = re.compile(r"[;&|<>$`'\"\\\n\r\x00-\x08\x0b-\x1f]")
_START = re.compile(r"^go 0x[0-9a-fA-F]+$")


def check_command(line):
    """None if LINE is on the read-only list, else the reason it is refused."""
    line = line.strip()
    if not line:
        return "empty command"
    if _BAD.search(line):
        return "metacharacter or control byte"
    words = line.split()
    cmd, args = words[0], words[1:]
    if any(not _ARG.match(a) for a in args):
        return "argument outside [A-Za-z0-9_.:/#@+=-]"
    if cmd in ("version", "bdinfo", "coninfo", "iminfo", "help", "?"):
        return None
    if cmd == "printenv":
        # printenv takes names only; "-a" style flags are not needed
        return None if not any(a.startswith("-") for a in args) else "printenv flag"
    if cmd in ("ls", "ext4ls", "fatls", "btrfsls"):
        return None
    if cmd == "btrfs":
        return None if args[:1] == ["ls"] else "btrfs other than ls"
    if re.match(r"^md(\.[bwlq])?$", cmd):
        return None
    if cmd == "mmc":
        if args and args[0] in _MMC_SUB:
            if args[0] == "dev" and any(not re.match(r"^\d+$", a) for a in args[1:]):
                return "mmc dev takes numbers only"
            return None
        return "mmc subcommand not read-only"
    return "not on the read-only list: %s" % cmd


def check_all(lines, start=None):
    for ln in lines:
        why = check_command(ln)
        if why:
            return "refused %r: %s" % (ln, why)
    if start is not None and not _START.match(start):
        return "refused start line %r: only 'go 0xADDR'" % start
    return None


def _redactor():
    path = os.path.join(os.path.dirname(os.path.abspath(__file__)), "cts", "console-redact.py")
    spec = importlib.util.spec_from_file_location("console_redact", path)
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod.redact


class Console:
    def __init__(self, sock):
        self.s = sock
        self.raw = bytearray()   # everything received
        self.buf = bytearray()   # since the last mark
        self.sent = bytearray()

    def pump(self, t):
        """Read for up to t seconds; returns when data came or time is up."""
        r, _, _ = select.select([self.s], [], [], t)
        if not r:
            return False
        try:
            d = self.s.recv(4096)
        except OSError:
            d = b""
        if not d:
            raise EOFError
        self.raw += d
        self.buf += d
        return True

    def send(self, b):
        self.sent += b
        self.s.sendall(b)

    def mark(self):
        self.buf.clear()

    def at_prompt(self):
        return bytes(self.buf).rstrip(b" ").endswith(b"=>") and self.buf.endswith(b" ")


def wait_prompt(c, bound, keys=False):
    """Wait for the prompt. With keys: from banner/autoboot line, send stop keys."""
    end = time.monotonic() + bound
    started = False
    n = 0
    last = 0.0
    while time.monotonic() < end:
        now = time.monotonic()
        try:
            c.pump(KEY_PERIOD)
        except EOFError:
            return False
        if keys and not started and HIT_RX.search(bytes(c.buf)):
            started = True
        if c.at_prompt() and (started or not keys):
            return True
        if keys and started and now - last >= KEY_PERIOD:
            # any key first; Ctrl-C as the fallback, alternating after the third
            c.send(b" " if n < 3 or n % 2 == 0 else b"\x03")
            n += 1
            last = now
    return False


def drain(c):
    while True:
        try:
            if not c.pump(QUIET):
                return
        except EOFError:
            return


def wait_linux(c, bound):
    end = time.monotonic() + bound
    while time.monotonic() < end:
        if LINUX_RX.search(bytes(c.raw)[c.linux_from:]):
            return True
        try:
            c.pump(0.2)
        except EOFError:
            return False
    return False


def ssh_reboot(say):
    host = os.environ.get("BOARD_HOST", "")
    if not host:
        say("no BOARD_HOST: reboot not possible")
        return False
    r = subprocess.run(["ssh", "-o", "BatchMode=yes", "-o", "ConnectTimeout=10",
                        "root@" + host, "reboot"], stdout=subprocess.DEVNULL,
                       stderr=subprocess.DEVNULL, timeout=60)
    say("reboot sent over ssh (exit %d)" % r.returncode)
    return True


def write_record(rec, c, verdict, cmds, redact):
    os.makedirs(rec, exist_ok=True)
    with open(os.path.join(rec, "transcript.txt"), "wb") as f:
        f.write(redact(bytes(c.raw).replace(b"\r", b"")))
    with open(os.path.join(rec, "verdict.txt"), "w") as f:
        f.write("verdict=%s\ncommands=%d\n" % (verdict, len(cmds)))


def session(addr, rec, cmds, start=None, reboot_fn=None, prompt_timeout=120.0,
            linux_wait=300.0, say=None, redact=None):
    say = say or (lambda m: print(m, file=sys.stderr, flush=True))
    redact = redact or _redactor()
    try:
        host, port = addr.rsplit(":", 1)
        s = socket.create_connection((host, int(port)), timeout=10)
    except (OSError, ValueError):
        say("cannot reach the console")
        print("verdict=needs-person")
        return 4, None
    c = Console(s)
    c.linux_from = 0
    verdict, code = "needs-person", 4
    try:
        if reboot_fn is not None:
            reboot_fn(say)           # once, never retried
        got = wait_prompt(c, prompt_timeout, keys=True)
        if not got:
            say("no prompt within %.0f s; nothing more sent" % prompt_timeout)
            verdict, code = "no-prompt", 3
        else:
            drain(c)
            for ln in cmds:
                c.mark()
                c.send(ln.strip().encode() + b"\r")
                end = time.monotonic() + CMD_BOUND
                while time.monotonic() < end and not (c.at_prompt() and len(c.buf) > len(ln)):
                    try:
                        c.pump(0.1)
                    except EOFError:
                        break
                if not c.at_prompt():
                    say("no prompt after %r; Ctrl-C" % ln)
                    c.send(b"\x03")
                    wait_prompt(c, 5.0)
            c.mark()
            c.linux_from = len(c.raw)
            c.send((start or "boot").encode() + b"\r")
            verdict, code = None, 0
        if verdict is None or verdict == "no-prompt":
            if verdict == "no-prompt":
                c.linux_from = 0
            ok = wait_linux(c, linux_wait)
            if not ok:
                verdict, code = "needs-person", 4
            elif verdict is None:
                verdict = "ok"
    finally:
        write_record(rec, c, verdict, cmds, redact)
        s.close()
    print("verdict=%s" % verdict)
    return code, c


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--record", required=True, help="record directory")
    ap.add_argument("--addr", default=os.environ.get("BOARD_UART", ""))
    ap.add_argument("--reboot", action="store_true")
    ap.add_argument("--cmd", action="append", default=[])
    ap.add_argument("--file")
    ap.add_argument("--start")
    ap.add_argument("--prompt-timeout", type=float, default=120.0)
    ap.add_argument("--linux-wait", type=float, default=300.0)
    a = ap.parse_args(argv)
    cmds = list(a.cmd)
    if a.file:
        with open(a.file) as f:
            cmds += [ln.strip() for ln in f if ln.strip() and not ln.lstrip().startswith("#")]
    why = check_all(cmds, a.start)
    if why:
        print(why, file=sys.stderr)
        return 2
    if not a.addr:
        print("no console address (--addr or BOARD_UART)", file=sys.stderr)
        return 2
    code, _ = session(a.addr, a.record, cmds, a.start,
                      ssh_reboot if a.reboot else None,
                      a.prompt_timeout, a.linux_wait)
    return code


if __name__ == "__main__":
    sys.exit(main())
