#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Host self-test of tools/x2_uboot_console.py: no board, no network but the
loopback. A fake Armadillo-X2 console (a TCP listener that plays U-Boot's
autoboot, its prompt and its line editing, and records every byte it gets)
stands for the bridge, and a fake `ssh` on PATH for the reboot.

usage: tools/x2_uboot_console_selftest.py

No row of tools/check.sh names this file: the gate runs it as one of the
self-tests tools/check_selftests.py lists (python3, from the repository's
root, TMPDIR its own directory).
"""
import importlib.util
import os
import re
import socket
import stat
import subprocess
import sys
import tempfile
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
TOOL = os.path.join(HERE, "x2_uboot_console.py")
REDACT = os.path.join(HERE, "cts", "console-redact.py")
LOOP = ".".join(["127", "0", "0", "1"])
# what the record must not hold, written so that this file does not hold it either
FAKE_MAC = ":".join(["00", "11", "0c", "aa", "bb", "cc"])
FAKE_IP = ".".join(["10", "20", "30", "40"])
FAKE_SERIAL = "00C9" + "00010203"
FAKE_UUID = "-".join(["0f1e2d3c", "4b5a", "6978", "8796", "a5b4c3d2e1f0"])
FAKE_HOST = "x2" + "-selftest-board"
COMMIT = "0123456789abcdef0123456789abcdef01234567"

spec = importlib.util.spec_from_file_location("x2_uboot_console", TOOL)
x2 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(x2)

BANNER = ["", "U-Boot SPL 2020.04-at30 (Jan 01 2026 - 00:00:00 +0000)", "Normal Boot",
          "NOTICE:  BL31: v2.4(release):2020.04-at30", "",
          "U-Boot 2020.04-at30 (Jan 01 2026 - 00:00:00 +0000)", "", "CPU:   i.MX8MP[8] rev1.1",
          "Model: Atmark-Techno Armadillo-X2 Series", "DRAM:  2 GiB", "Net:   eth0: ethernet@30be0000"]
KERNEL = ["Starting kernel ...", "", "[    0.000000] Linux version 6.12.105-0-at (builder@buildhost)",
          "Welcome to Alpine Linux 3.22", "armadillo login: "]
IMAGE = ["*** Booting Zephyr OS build v4.2 ***", "gl_test: all: PASS"]
OUTPUT = {
    "version": ["U-Boot 2020.04-at30 (Jan 01 2026 - 00:00:00 +0000)", "aarch64-alpine-linux-musl-gcc 14.2.0"],
    "printenv": ["bootcmd=run loadimage && run mmcboot", "bootdelay=2", "ethaddr=" + FAKE_MAC,
                 "ipaddr=" + FAKE_IP, "serial#=" + FAKE_SERIAL, "upgrade_available=0"],
    "mmc part": ["", "Partition Map for MMC device 2  --   Partition Type: EFI", "",
                 "Part\tStart LBA\tEnd LBA\t\tName", "\tAttributes", "\tType GUID", "\tPartition GUID",
                 "  5\t0x00145000\t0x01d5a7de\t\"app\"", "\tguid:\t" + FAKE_UUID],
    "md.l 0x30370090 4": ["30370090: dead0002 00000000 00000000 00000000    ................"],
    "ls mmc 2:5 /": ["DIR  tmp", "DIR  volumes"],
}


class FakeX2:
    """One console client, one boot. Options:
    stop      "space" (any key stops the autoboot), "ctrlc" (only Ctrl-C) or
              "never" (the board boots on)
    prompt    what it prints as the prompt
    trigger   a file: the boot starts when it exists (the fake ssh makes it)
    silent    no boot at all
    busy      says "busy" as a held bridge does
    garble    {line: n}: the first n echoes of that line lose a character
    hang      a line after which no prompt comes until Ctrl-C
    int_late  seconds before the answer to a Ctrl-C that drops a typed line
    echo_late (line, seconds): the first echo of that line is whole and comes
              that late; `garble` starts with the next one
    slow      {line: seconds} before its output
    size      what `load` says it read
    hangup    the console closes right after the kernel's lines
    crc       what `crc32` prints
    """

    def __init__(self, **opt):
        self.opt = dict(stop="space", prompt=x2.PROMPT_TEXT, trigger=None, silent=False, busy=False,
                        garble={}, hang=None, slow={}, size=1024, crc="1a2b3c4d", hangup=False,
                        int_late=0, echo_late=None)
        self.opt.update(opt)
        self.garble = dict(self.opt["garble"])
        self.rx = b""               # every byte received
        self.pre = None             # how many of them before the prompt went out
        self.lines = []             # the lines that got their CR, in order
        self.empty_cr = 0           # CRs on an empty line (U-Boot would repeat the last command)
        self.accepted = 0
        self.srv = socket.socket()
        self.srv.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        self.srv.bind((LOOP, 0))
        self.srv.listen(1)
        self.port = self.srv.getsockname()[1]
        self.addr = "%s:%d" % (LOOP, self.port)
        self.t = threading.Thread(target=self._guard, daemon=True)
        self.t.start()

    def _guard(self):
        try:
            # No time limit: test_cli starts several processes before the one that
            # connects, and the thread is a daemon, it ends with the self-test.
            c, _ = self.srv.accept()
            self.accepted += 1
            c.settimeout(0.02)
            try:
                self.run(c)
            finally:
                c.close()
        except OSError:
            pass
        finally:
            self.srv.close()

    def out(self, c, lines, gap=0.005):
        for ln in lines:
            c.sendall(ln.encode() + b"\r\n")
            time.sleep(gap)

    def read(self, c, secs):
        """Bytes received within `secs` (b"" on silence), None when closed."""
        t_end, got = time.time() + secs, b""
        while time.time() < t_end and not got:
            try:
                d = c.recv(256)
            except socket.timeout:
                continue
            if not d:
                return None
            got += d
        self.rx += got
        return got

    def linux(self, c):
        """The kernel's lines; then, as a board does, the console stays open
        until the client closes it. With hangup, the console closes (FIN) right
        after the kernel's lines, as a bridge that drops the line."""
        self.out(c, KERNEL[:-1])
        c.sendall(KERNEL[-1].encode())
        if self.opt["hangup"]:
            c.shutdown(socket.SHUT_WR)
        t_end = time.time() + 30
        while time.time() < t_end:
            if self.read(c, 0.05) is None:
                return

    def run(self, c):
        o = self.opt
        if o["busy"]:
            c.sendall(b"Port already in use: busy\r\n")
            self.read(c, 1.0)
            return
        t_end = time.time() + 30
        while o["silent"] or (o["trigger"] and not os.path.exists(o["trigger"])):
            if self.read(c, 0.05) is None or time.time() > t_end:
                return
        self.out(c, BANNER)
        c.sendall(b"Hit any key to stop autoboot:  2 ")
        # The countdown runs out only where the board is to boot on. A client that
        # has to stop it does not race it: a host that stalls for seconds would
        # lose. The tool's own MISS_WINDOW ends a session that sends no stop key.
        t_end, stopped = time.time() + (2.0 if o["stop"] == "never" else float("inf")), False
        while time.time() < t_end and not stopped:
            d = self.read(c, 0.02)
            if d is None:
                return
            stopped = (o["stop"] == "space" and bool(d)) or (o["stop"] == "ctrlc" and b"\x03" in d)
        c.sendall(b"\b\b\b 0 \r\n")
        if not stopped:
            self.linux(c)
            return
        self.pre = len(self.rx)
        c.sendall(o["prompt"].encode())
        self.editor(c)

    def editor(self, c):
        o, buf, hung = self.opt, b"", False
        late, whole = o["echo_late"], False
        t_end = time.time() + 30
        while time.time() < t_end:
            d = self.read(c, 0.05)
            if d is None:
                return
            for b in d:
                if b == 3:
                    if buf.strip():
                        time.sleep(o["int_late"])
                    buf, hung, whole = b"", False, False
                    c.sendall(b"<INTERRUPT>\r\n" + o["prompt"].encode())
                elif hung:
                    pass
                elif b == 13:
                    line, buf, whole = buf.decode().strip(), b"", False
                    c.sendall(b"\r\n")
                    if not line:
                        self.empty_cr += 1
                        c.sendall(o["prompt"].encode())
                        continue
                    self.lines.append(line)
                    if line == "boot":
                        self.linux(c)
                        return
                    if line.endswith("go 0x60000000"):
                        self.out(c, IMAGE)
                        time.sleep(0.2)
                        self.out(c, BANNER)                 # the image's watchdog reset
                        c.sendall(b"Hit any key to stop autoboot:  2 \b\b\b 0 \r\n")
                        self.linux(c)
                        return
                    time.sleep(o["slow"].get(line, 0))
                    if line == o["hang"]:
                        hung = True
                        continue
                    if line.startswith("load "):
                        self.out(c, ["%d bytes read in 25 ms (40 KiB/s)" % o["size"]])
                    elif line.startswith("crc32 "):
                        self.out(c, ["crc32 for 60000000 ... 600003ff ==> %s" % o["crc"]])
                    else:
                        self.out(c, OUTPUT.get(line, ["Unknown command '%s' - try 'help'" % line.split()[0]]))
                    c.sendall(o["prompt"].encode())
                else:
                    key = (buf + bytes([b])).decode().strip()
                    left = [k for k in self.garble if k.startswith(key) and len(key) == 2 and self.garble[k] > 0]
                    buf += bytes([b])
                    if late and late[0].startswith(buf.decode()):
                        time.sleep(late[1])
                        late, whole = None, True
                    if left and not whole:
                        self.garble[left[0]] -= 1
                        continue                            # this character is not echoed
                    c.sendall(bytes([b]))


# ---------------------------------------------------------------- the checks

fails = []
nchecks = 0


def check(name, ok, why=""):
    global nchecks
    nchecks += 1
    print("%s %s%s" % ("ok:  " if ok else "FAIL:", name, "" if ok or not why else ": " + str(why)[-400:]))
    if not ok:
        fails.append(name)


ALLOWED = [
    "version", "bdinfo", "coninfo", "help", "help mmc", "help env print", "printenv", "printenv -a",
    "printenv bootcmd", "printenv bootcmd upgrade_available serial#", "env print", "env print -a bootcmd",
    "mmc list", "mmc dev", "mmc dev 2", "mmc info", "mmc part", "ls mmc 2:5 /", "ls mmc 2:5 /tmp/yakogl",
    "ls mmc 2", "ext4ls mmc 2:3 /", "fatls mmc 2:1", "md 0x30370090", "md.l 0x30370090 4", "md.b 60000000 100",
    "md.q 0x30370090 1", "iminfo", "iminfo 0x60000000", "  version", "mmc  part",
]
REFUSED = [
    # what the item names
    "setenv bootcmd run x", "setenv foo", "saveenv", "env set foo bar", "env save", "env delete foo",
    "env default -a", "env erase", "env import 0x60000000", "env edit bootcmd", "env", "editenv bootcmd",
    "askenv foo", "mmc write 0x60000000 0 1", "mmc erase 0 1", "mmc swrite 0x60000000 0", "mmc partconf 2 0 1 0",
    "mmc partconf 2", "mmc bootbus 2 0 0 0", "mmc rst-function 2 1", "mmc bootpart-resize 2 1 1",
    "mmc hwpartition", "mmc setdsr 1", "mmc wp", "mmc read 0x60000000 0 1", "mmc rescan", "mmc",
    "fuse prog 0 0 1", "fuse read 0 0", "fuse", "mw 0x30370090 0", "mw.l 0x30370090 0 1", "nm 0x30370090",
    "nm.l 0x30370090", "mm 0x30370090", "mm.b 0x30370090", "cp 0x60000000 0x61000000 10",
    "cp.b 0x60000000 0x61000000 10", "i2c mw 0x25 0 0", "i2c write 0x60000000 0x25 0 1", "i2c md 0x25 0",
    "i2c probe", "bootcount reset", "bootcount print", "ums 0 mmc 2", "fastboot 0", "dfu 0 mmc 2",
    "run bootcmd", "run rollback", "run yako_hook", "run",
    # how a session ends is the tool's own business
    "boot", "bootd", "reset", "go 0x60000000", "booti 0x40480000", "bootm", "source 0x60000000",
    "load mmc 2:5 0x60000000 /tmp/yakogl/zephyr.bin", "ext4load mmc 2:3 0x60000000 /x", "crc32 0x60000000 10",
    "crc32 0x60000000 10 0x61000000", "setexpr x 1 + 1", "gpio set 1", "tftpboot", "dhcp",
    # one plain command per line
    "version; saveenv", "version;saveenv", "version && saveenv", "version || saveenv", "version | saveenv",
    "printenv $bootcmd", "printenv ${bootcmd}", "printenv 'a'", 'printenv "a"', "printenv a\\", "printenv `a`",
    "version > x", "foo=bar", "version\nsaveenv", "version\rsaveenv", "version\tx", "version\x03", "versíon",
    "", "   ", "x" * 501,
    # U-Boot's abbreviations and spellings that are not on the list
    "sav", "save", "sete foo", "pri", "ver", "VERSION", "Version", "md.x 0", "mdd 0", "?", "btrsubvol mmc 2:5",
    "ext4write mmc 2:3 0x60000000 /x 10", "fatwrite mmc 2:1 0x60000000 x 10",
    # a read-only command in a form that is not
    "version x", "bdinfo -a", "mmc dev 2 1", "mmc dev 2 0", "mmc dev 9", "mmc list x", "mmc part 2",
    "ls usb 0", "ls mmc", "ls", "ls mmc 2:5 tmp", "ls mmc 2:5 / x", "ext4ls nvme 0:1 /", "md", "md.l",
    "md.l 0x30370090 101", "md.l 0x30370090 4 4", "md.l zz", "iminfo 0x60000000 1", "printenv -x",
    "printenv -a -a", "printenv 1x", "help 'x'",
]


def test_check():
    for c in ALLOWED:
        check("allowed: %r" % c, x2.check_command(c) is None, x2.check_command(c))
    for c in REFUSED:
        check("refused: %r" % c[:40], x2.check_command(c) is not None)
    check("refused: not a string", x2.check_command(None) is not None and x2.check_command(b"version") is not None)
    why = x2.check_command("mmc partconf 2 0 1 0") or ""
    check("the reason names the command and why", "mmc partconf" in why and "eMMC" in why, why)
    check("check_all lists every refused command",
          [c for c, _ in x2.check_all(["version", "saveenv", "mmc part", "run x"])] == ["saveenv", "run x"])
    # every first word of the read-only list is a whole U-Boot command name: nothing but these is typed
    names = sorted(set(x2.READ_ONLY) | {a for a, _ in x2.READ_ONLY_SUB})
    check("the read-only list is what the header says",
          names == sorted(["version", "bdinfo", "coninfo", "help", "printenv", "ls", "ext4ls", "fatls", "iminfo",
                           "md", "md.b", "md.w", "md.l", "md.q", "env", "mmc"]), names)
    check("the sub-command list is what the header says",
          sorted(x2.READ_ONLY_SUB) == [("env", "print"), ("mmc", "dev"), ("mmc", "info"), ("mmc", "list"),
                                       ("mmc", "part")])
    check("no refusal reason lets a command through", not set(x2.WHY) & set(x2.READ_ONLY))


def raises(fn, *a, **kw):
    try:
        fn(*a, **kw)
    except ValueError:
        return True
    return False


def test_start_lines():
    load, crc, go = x2.start_lines("/tmp/yakogl/zephyr.bin", 1024, crc32="1a2b3c4d")
    check("start lines", (load, crc, go) == ("load mmc 2:5 0x60000000 /tmp/yakogl/zephyr.bin",
                                             "crc32 0x60000000 0x400",
                                             "dcache off; icache off; go 0x60000000"), (load, crc, go))
    check("start lines: no crc line without --crc32", x2.start_lines("/tmp/a", 1)[1] is None)
    check("start lines: none of them is a COMMAND", all(x2.check_command(x) for x in (load, crc, go)))
    for name, a, kw in (("a relative path", ("tmp/a", 1), {}), ("a path with ..", ("/tmp/../a", 1), {}),
                        ("a path with a space", ("/tmp/a; saveenv", 1), {}), ("size 0", ("/tmp/a", 0), {}),
                        ("a size that is not a number", ("/tmp/a", "1"), {}), ("a huge size", ("/tmp/a", 1 << 29), {}),
                        ("a bad part", ("/tmp/a", 1), {"part": "2:5;x"}), ("a bad addr", ("/tmp/a", 1), {"addr": "60000000"}),
                        ("an addr with a tail", ("/tmp/a", 1), {"addr": "0x60000000; saveenv"}),
                        ("a bad crc", ("/tmp/a", 1), {"crc32": "1A2B3C4D"})):
        check("start lines refuse %s" % name, raises(x2.start_lines, *a, **kw))


def test_ssh():
    argv = x2.ssh_reboot_argv(x2.board_host("root" + "@" + FAKE_HOST))
    opts = [argv[i + 1] for i, a in enumerate(argv) if a == "-o"]
    check("ssh reboot as root", argv[0] == "ssh" and argv[-2:] == ["root" + "@" + FAKE_HOST, "reboot"], argv)
    check("ssh checks the host key and keeps known_hosts as it is",
          "StrictHostKeyChecking=yes" in opts and "UpdateHostKeys=no" in opts and "BatchMode=yes" in opts
          and not any(re.search(r"accept-new|StrictHostKeyChecking=(no|off|ask)", a) for a in argv), argv)
    check("ssh takes a bare host too", x2.ssh_reboot_argv(x2.board_host(FAKE_HOST))[-2] == "root" + "@" + FAKE_HOST)
    kh = x2.ssh_reboot_argv(FAKE_HOST, "/k/h")
    check("X2_KNOWN_HOSTS is one file and no other", "UserKnownHostsFile=/k/h" in kh and "GlobalKnownHostsFile=/dev/null" in kh
          and "StrictHostKeyChecking=yes" in kh)
    for name, v in (("unset", None), ("empty", ""), ("another user", "admin" + "@" + FAKE_HOST),
                    ("an option", "-oProxyCommand=x"), ("an option after root@", "root" + "@" + "-oProxyCommand=x"),
                    ("a space", "host reboot"), ("a shell character", "host;reboot"), ("two @", "a@b" + "@" + "c")):
        check("BOARD_HOST refused: %s" % name, raises(x2.board_host, v))
    c = x2.head_commit()
    check("head_commit is a commit or nothing", c is None or re.fullmatch(r"[0-9a-f]{40}", c) is not None)


def drive(fake, commands, tmp, before=None, **kw):
    """One in-process session against `fake`. (exit code, session, events)."""
    events = []
    s = socket.create_connection((LOOP, fake.port), timeout=10)
    s.settimeout(0.02)
    n = len(os.listdir(tmp))
    sink = x2._Sink(os.path.join(tmp, "raw%d" % n), os.path.join(tmp, "st%d" % n))
    sess = x2.Session(s, sink, commands, events.append, **kw)
    if before:
        before(sess)
    res = {}

    def run():
        res["code"] = 4 if sess.busy() else sess.run()

    t = threading.Thread(target=run, daemon=True)
    t.start()
    t.join(60)
    sink.close()
    s.close()
    fake.t.join(5)
    if t.is_alive():
        res["code"] = "the session did not return"
    return res.get("code"), sess, events


def keys_only(b):
    return b.strip(b" \x03") == b""


def typed(fake):
    """What the fake received after its prompt went out, stop keys dropped."""
    return fake.rx[fake.pre:] if fake.pre is not None else b""


def test_sessions(tmp):
    cmds = ["version", "printenv", "md.l 0x30370090 4", "ls mmc 2:5 /"]

    fake = FakeX2()
    code, sess, ev = drive(fake, cmds, tmp, wait=30, tail=0.2)
    check("ok: exit 0", code == 0, (code, sess.verdict, ev[-3:]))
    check("ok: the commands once, in order, then boot", fake.lines == cmds + ["boot"], fake.lines)
    check("ok: only stop keys before the prompt", fake.pre is not None and fake.pre >= 1 and keys_only(fake.rx[:fake.pre]))
    check("ok: no CR on an empty line", fake.empty_cr == 0)
    check("ok: every command's answer", [st for _, st, _ in sess.results] == ["ok"] * 4
          and "2020.04-at30" in sess.results[0][2] and "upgrade_available=0" in sess.results[1][2]
          and "dead0002" in sess.results[2][2] and "volumes" in sess.results[3][2], sess.results)
    check("ok: an answer holds neither the echo nor the prompt",
          not any(x2.PROMPT_TEXT.strip() in out or out.startswith(c) for c, _, out in sess.results), sess.results)
    check("ok: the verdict", "every command ran" in sess.verdict and "the kernel started" in sess.verdict, sess.verdict)
    check("ok: no address in the events", not any(LOOP in e or str(fake.port) in e for e in ev))

    fake = FakeX2(stop="ctrlc")
    code, sess, ev = drive(fake, cmds[:1], tmp, wait=30, tail=0.2)
    check("Ctrl-C fallback: exit 0 and boot last", code == 0 and fake.lines == ["version", "boot"], (code, fake.lines, ev[-3:]))
    check("Ctrl-C fallback: spaces first, then Ctrl-C", fake.rx[:fake.pre].startswith(b" ") and b"\x03" in fake.rx[:fake.pre])

    fake = FakeX2(stop="never")
    code, sess, ev = drive(fake, cmds, tmp, wait=30, tail=0.2)
    check("autoboot not stopped: exit 5", code == 5, (code, sess.verdict))
    check("autoboot not stopped: nothing but stop keys sent, no line", keys_only(fake.rx) and fake.lines == [], fake.rx[-40:])

    fake = FakeX2(silent=True)
    code, sess, ev = drive(fake, cmds, tmp, wait=0.5, tail=0.2)
    check("no boot: exit 5 and not one byte sent", code == 5 and fake.rx == b"", (code, fake.rx))

    fake = FakeX2(busy=True)
    code, sess, ev = drive(fake, cmds, tmp, wait=5, tail=0.2)
    check("busy bridge: exit 4 and not one byte sent", code == 4 and fake.rx == b"" and "busy" in sess.verdict, (code, fake.rx))

    fake = FakeX2(garble={"printenv": 1})
    code, sess, ev = drive(fake, cmds, tmp, wait=30, tail=0.2)
    check("a wrong echo: Ctrl-C, typed again, run once", code == 0 and fake.lines == cmds + ["boot"]
          and any("echo wrong" in e for e in ev), (code, fake.lines))

    fake = FakeX2(garble={"printenv": 99})
    code, sess, ev = drive(fake, cmds, tmp, wait=30, tail=0.2)
    check("an echo wrong every time: exit 6, the command never run, boot typed",
          code == 6 and fake.lines == ["version", "boot"] and sess.results[-1][:2] == ("printenv", "echo"),
          (code, fake.lines, sess.results))

    fake = FakeX2(garble={"boot": 99})
    code, sess, ev = drive(fake, cmds[:1], tmp, wait=30, tail=0.2)
    check("boot's echo wrong every time: typed blind after Ctrl-C", fake.lines == ["version", "boot"]
          and code == 0 and any("without a checked echo" in e for e in ev), (code, fake.lines, ev[-4:]))

    # The orders in which what the board said before was taken for the echo of `boot`: the prompt
    # holds "boot", so a late answer to Ctrl-C read as one (also one later than the tool waits for
    # it); and a late echo of the attempt before.
    for name, late in (("the answer to Ctrl-C comes after the next line was typed", {"int_late": 0.3}),
                       ("the answer to Ctrl-C comes after the tool stopped waiting for it",
                        {"int_late": x2.INTERRUPT_BOUND + 0.3}),
                       ("an echo comes after its attempt was given up", {"echo_late": ("boot", x2.ECHO_BOUND + 0.3)})):
        fake = FakeX2(garble={"boot": 99}, **late)
        code, sess, ev = drive(fake, cmds[:1], tmp, wait=30, tail=0.2)
        check("%s: not an echo of boot, typed blind" % name, fake.lines == ["version", "boot"]
              and code == 0 and any("without a checked echo" in e for e in ev), (code, fake.lines, ev[-4:]))

    fake = FakeX2(hang="printenv")
    code, sess, ev = drive(fake, cmds, tmp, wait=30, tail=0.2, cmd_bound=2.0)
    check("a command without a prompt: exit 6, Ctrl-C, boot, nothing after it",
          code == 6 and fake.lines == ["version", "printenv", "boot"] and sess.results[-1][1] == "no prompt",
          (code, fake.lines, sess.verdict))

    fake = FakeX2(prompt="# ")
    code, sess, ev = drive(fake, cmds, tmp, wait=30, tail=0.2)
    check("a prompt it cannot read: Ctrl-C and boot blind, exit 7, no command",
          code == 7 and fake.lines == ["boot"] and "blind" in sess.verdict, (code, fake.lines, sess.verdict))
    # The blind `boot` is answered before the session ends. A session that
    # closed right after the CR left the console's bytes unread, so the close
    # was a RST that could reach the fake (or a bridge) before it ran the line.
    check("a prompt it cannot read: the kernel line was read before the session ended",
          b"Starting kernel" in sess.since and sess.verdict.endswith("the kernel started"), sess.verdict)

    fake = FakeX2(prompt="# ", hangup=True)
    code, sess, ev = drive(fake, cmds, tmp, wait=30, tail=0.2)
    check("a console that closes after the kernel line: the kernel started, exit 7",
          code == 7 and fake.lines == ["boot"] and sess.verdict.endswith("the kernel started"), (code, sess.verdict))

    fake = FakeX2(hangup=True)
    code, sess, ev = drive(fake, cmds, tmp, wait=30, tail=0.2)
    check("a console that closes after the kernel line: every command ran, exit 0",
          code == 0 and fake.lines == cmds + ["boot"] and sess.verdict.endswith("the kernel started"),
          (code, sess.verdict))

    fake = FakeX2(prompt="Armadillo => ")
    code, sess, ev = drive(fake, cmds[:2], tmp, wait=30, tail=0.2)
    check("another prompt ending in =>: read as the prompt", code == 0 and fake.lines == cmds[:2] + ["boot"], (code, fake.lines))

    fake = FakeX2(slow={"printenv": 1.0})
    stop_at = []

    def arm(sess):
        def fire():
            while "printenv" not in fake.lines:
                time.sleep(0.01)
            stop_at.append(len(fake.lines))
            sess.stop = True
        threading.Thread(target=fire, daemon=True).start()

    code, sess, ev = drive(fake, cmds, tmp, before=arm, wait=30, tail=0.2)
    check("SIGTERM in a command: exit 6, boot typed, nothing after it",
          code == 6 and fake.lines == ["version", "printenv", "boot"] and "signal" in sess.verdict,
          (code, fake.lines, sess.verdict))

    # the last guard: a line that is not read-only never reaches the console, whoever asks
    fake = FakeX2()
    code, sess, ev = drive(fake, ["version", "saveenv", "printenv"], tmp, wait=30, tail=0.2)
    check("a forbidden line past the first check: not one byte of it sent, boot typed",
          code == 6 and fake.lines == ["version", "boot"] and b"saveenv" not in fake.rx and b"s\x03" not in fake.rx
          and "refused before sending" in sess.verdict, (code, fake.lines, sess.verdict))
    check("send() refuses what is neither read-only nor the session's own",
          all(raises(sess.send, x) for x in ("saveenv", "go 0x60000000", "run bootcmd", "dcache off; icache off; go 0x60000000")))

    # --start: the image and not boot
    load, crc, go = x2.start_lines("/tmp/yakogl/zephyr.bin", 1024, crc32="1a2b3c4d")
    start = {"load": load, "crc": crc, "go": go, "size": 1024, "crc32": "1a2b3c4d"}
    fake = FakeX2()
    code, sess, ev = drive(fake, cmds[:1], tmp, start=start, wait=30, tail=0.2, run_bound=10)
    check("--start: the commands, load, crc32, go, and no boot",
          code == 0 and fake.lines == ["version", load, crc, go] and "kernel started again" in sess.verdict,
          (code, fake.lines, sess.verdict))
    check("--start: the image ran and the board came back", b"gl_test: all: PASS" in sess.since and b"Starting kernel" in sess.since)

    fake = FakeX2(size=1000)
    code, sess, ev = drive(fake, [], tmp, start=start, wait=30, tail=0.2, run_bound=10)
    check("--start: a short read is not started, boot typed", code == 6 and fake.lines == [load, "boot"],
          (code, fake.lines, sess.verdict))

    fake = FakeX2(crc="deadbeef")
    code, sess, ev = drive(fake, [], tmp, start=start, wait=30, tail=0.2, run_bound=10)
    check("--start: a wrong crc32 is not started, boot typed", code == 6 and fake.lines == [load, crc, "boot"],
          (code, fake.lines, sess.verdict))

    # the reboot: after the console is open, and the console loop does not wait for it
    order = []

    class Reboot:
        def start(self, ev):
            order.append(("reboot", fake.accepted))
            open(trigger, "w").close()

        def poll(self, ev):
            pass

    trigger = os.path.join(tmp, "trigger-inproc")
    fake = FakeX2(trigger=trigger)
    code, sess, ev = drive(fake, cmds[:1], tmp, reboot=Reboot(), wait=30, tail=0.2)
    check("--reboot: once, with the console already open", code == 0 and order == [("reboot", 1)]
          and fake.lines == ["version", "boot"], (code, order, fake.lines))


def cli(args, env, tmp, timeout=120):
    e = {k: v for k, v in os.environ.items() if not k.startswith(("BOARD_", "X2_"))}
    e.update(env)
    r = subprocess.run([sys.executable, TOOL] + args, capture_output=True, text=True, timeout=timeout, env=e, cwd=tmp)
    return r.returncode, r.stdout + r.stderr


def fake_ssh(tmp, trigger):
    """A directory with an `ssh` that records its arguments and starts the fake's boot."""
    d = os.path.join(tmp, "bin")
    os.makedirs(d, exist_ok=True)
    log = os.path.join(tmp, "ssh.args")
    p = os.path.join(d, "ssh")
    with open(p, "w") as f:
        f.write("#!/bin/sh\nprintf '%%s\\n' \"$@\" >> '%s'\n: > '%s'\nexit 255\n" % (log, trigger))
    os.chmod(p, os.stat(p).st_mode | stat.S_IXUSR)
    return d, log


def record_text(rec):
    out = {}
    for name in sorted(os.listdir(rec)):
        with open(os.path.join(rec, name), "rb") as f:
            out[name] = f.read().decode("utf-8", "replace")
    return out


def test_cli(tmp):
    code, out = cli(["check", "version", "printenv bootcmd", "mmc part"], {}, tmp)
    check("cli check: read-only commands pass", code == 0, out)
    code, out = cli(["check", "version", "saveenv"], {}, tmp)
    check("cli check: one refused command is exit 2 with the reason", code == 2 and "saveenv" in out and "environment" in out, out)
    code, out = cli([], {}, tmp)
    check("cli: no argument is the usage, exit 2", code == 2 and "x2_uboot_console.py session" in out)
    code, out = cli(["session", os.path.join(tmp, "r-noenv"), "version"], {}, tmp)
    check("cli session: no BOARD_UART is exit 3, no record", code == 3 and "BOARD_UART" in out
          and not os.path.exists(os.path.join(tmp, "r-noenv")), out)

    # a refused command: before the console, before ssh, before the record
    trigger = os.path.join(tmp, "trigger-refused")
    bindir, sshlog = fake_ssh(tmp, trigger)
    path = bindir + os.pathsep + os.environ.get("PATH", "")
    fake = FakeX2(trigger=trigger)
    rec = os.path.join(tmp, "r-refused")
    env = {"BOARD_UART": fake.addr, "BOARD_HOST": "root" + "@" + FAKE_HOST, "PATH": path}
    code, out = cli(["session", rec, "--reboot", "version", "mmc partconf 2 0 1 0", "printenv"], env, tmp)
    time.sleep(0.3)
    check("cli session: a refused command is exit 2", code == 2 and "mmc partconf" in out and "nothing was sent" in out, out)
    check("cli session: refused before the console was opened", fake.accepted == 0 and fake.rx == b"")
    check("cli session: refused before ssh ran", not os.path.exists(sshlog) and not os.path.exists(trigger))
    check("cli session: refused before the record was made", not os.path.exists(rec))
    lst = os.path.join(tmp, "bad.list")
    with open(lst, "w") as f:
        f.write("# a list\nversion\n\nsetenv bootdelay 0\n")
    code, out = cli(["session", rec, "--reboot", "--file", lst], env, tmp)
    check("cli session: a refused command of a list file as well", code == 2 and "setenv" in out and fake.accepted == 0
          and not os.path.exists(sshlog) and not os.path.exists(rec), out)
    code, out = cli(["session", rec, "--reboot", "--start", "/tmp/a; saveenv", "--size", "10"], env, tmp)
    check("cli session: a bad --start is exit 2, nothing opened", code == 2 and fake.accepted == 0 and not os.path.exists(sshlog), out)
    code, out = cli(["session", rec, "--reboot", "version"], dict(env, BOARD_HOST="-oProxyCommand=x"), tmp)
    check("cli session: a BOARD_HOST that is an option is exit 3, nothing opened",
          code == 3 and fake.accepted == 0 and not os.path.exists(sshlog), out)
    full = os.path.join(tmp, "r-full")
    os.makedirs(full)
    open(os.path.join(full, "README.md"), "w").close()
    code, out = cli(["session", full, "--reboot", "version"], env, tmp)
    check("cli session: a record directory with files is exit 3, nothing opened",
          code == 3 and fake.accepted == 0 and not os.path.exists(sshlog), out)

    # the whole session through the CLI, on the same fake: reboot, commands, boot, the redacted record
    lst = os.path.join(tmp, "survey.list")
    with open(lst, "w") as f:
        f.write("# the first prompt survey\nversion\nprintenv\n\nmmc part\n")
    rec = os.path.join(tmp, "records", "x2", "20260101-0000-uboot-prompt-01234567")
    code, out = cli(["session", rec, "--reboot", "--file", lst, "--wait", "30", "--tail", "0.3", "--commit", COMMIT,
                     "md.l 0x30370090 4"], env, tmp)
    fake.t.join(5)
    want = ["version", "printenv", "mmc part", "md.l 0x30370090 4"]
    check("cli session: exit 0", code == 0, out)
    check("cli session: the list, then the arguments, then boot", fake.lines == want + ["boot"], fake.lines)
    args = open(sshlog).read().split("\n") if os.path.exists(sshlog) else []
    check("ok: ssh reboot as root", args[-3:] == ["root" + "@" + FAKE_HOST, "reboot", ""], args)
    check("ok: ssh reboot checks the host key (StrictHostKeyChecking=yes, UpdateHostKeys=no)",
          "StrictHostKeyChecking=yes" in args and "UpdateHostKeys=no" in args
          and not any(re.search(r"accept-new|StrictHostKeyChecking=(no|off|ask)", a) for a in args), args)
    check("ok: ssh ran once", args.count("reboot") == 1, args)
    files = record_text(rec) if os.path.isdir(rec) else {}
    check("record: its files and no UNREDACTED mark", sorted(files) == sorted(x2.RECORD_FILES), sorted(files))
    readme = files.get("README.md", "")
    check("record: README starts with the commit", readme.startswith("commit: %s\n" % COMMIT), readme[:80])
    check("record: README says it ran on the X2 and how it ended",
          "Armadillo-X2" in readme and "ran on the X2" in readme and "exit code: 0" in readme
          and "| `mmc part` | ok |" in readme, readme)
    r = subprocess.run([sys.executable, "-I", REDACT, "--check-readme", rec], capture_output=True, text=True)
    check("record: console-redact.py --check-readme accepts it", r.returncode == 0, r.stdout + r.stderr)
    tr = files.get("transcript.txt", "")
    check("record: the transcript has each command and its answer",
          all((x2.PROMPT_TEXT + c + "\n") in tr for c in want) and "2020.04-at30" in tr and "dead0002" in tr
          and (x2.PROMPT_TEXT + "boot") not in tr, tr)
    check("record: commands.txt", files.get("commands.txt") == "".join(c + "\n" for c in want))
    check("record: the console log has the boot, the session and the kernel",
          all(x in files.get("console.log", "") for x in ("Hit any key", "upgrade_available=0", "Starting kernel")))
    check("record: the stamped log has times", re.search(r"(?m)^\d{9,}\.\d{3} U-Boot 2020", files.get("console.stamped", "")) is not None)
    everything = "\n".join(files.values()) + out
    for name, secret in (("the MAC", FAKE_MAC), ("the address", FAKE_IP), ("the serial", FAKE_SERIAL),
                         ("the partition UUID", FAKE_UUID), ("BOARD_HOST", FAKE_HOST), ("the bridge's host", LOOP),
                         ("the bridge's port", ":%d" % fake.port)):
        check("record: %s is in no file and no message" % name, secret not in everything)
    check("record: the redaction marks are there", all(m in files.get("transcript.txt", "") for m in
                                                       ("ethaddr=<mac>", "ipaddr=<addr>", "serial#=<serial>", "<uuid>")), tr)
    check("record: events.log has what the tool did",
          all(x in files.get("events.log", "") for x in ("rebooting the board through ssh", "autoboot stopped",
                                                         "boot typed", "result: every command ran")))

    # an unreachable console: exit 4, a record that says so, no address anywhere
    s = socket.socket()
    s.bind((LOOP, 0))
    port = s.getsockname()[1]
    s.close()
    rec = os.path.join(tmp, "r-unreachable")
    os.unlink(sshlog)
    code, out = cli(["session", rec, "--reboot", "--commit", COMMIT, "version"],
                    dict(env, BOARD_UART="%s:%d" % (LOOP, port)), tmp)
    files = record_text(rec) if os.path.isdir(rec) else {}
    check("unreachable console: exit 4, no reboot", code == 4 and not os.path.exists(sshlog), out)
    check("unreachable console: the record says so and names no address",
          "could not be reached" in files.get("README.md", "") and x2.MARK not in files
          and LOOP not in "\n".join(files.values()) + out and str(port) not in "\n".join(files.values()) + out, files)

    # a record that cannot be redacted keeps its mark and is exit 8
    rec = os.path.join(tmp, "r-mark")
    os.makedirs(rec)
    with open(os.path.join(rec, "console.log"), "w") as f:
        f.write("ethaddr=%s\n" % FAKE_MAC)
    open(os.path.join(rec, x2.MARK), "w").close()
    saved, x2.REDACT = x2.REDACT, os.path.join(tmp, "no-such-redact.py")
    try:
        code = x2._finish(rec, {}, 0)
    finally:
        x2.REDACT = saved
    check("redaction failed: exit 8 and the UNREDACTED mark stays", code == 8 and os.path.exists(os.path.join(rec, x2.MARK)))
    code = x2._finish(rec, {}, 0)
    check("redaction done: the mark goes, the exit code stays",
          code == 0 and not os.path.exists(os.path.join(rec, x2.MARK))
          and open(os.path.join(rec, "console.log")).read() == "ethaddr=<mac>\n")


def main():
    if len(sys.argv) != 1:
        sys.exit(__doc__)
    # the tool's own timing is for a board; the fake answers at once
    x2.QUIET, x2.QUIET_BOUND, x2.BUSY_WINDOW = 0.05, 0.5, 0.3
    x2.CTRLC_AFTER, x2.CTRLC_PERIOD, x2.MISS_WINDOW = 0.3, 0.1, 6.0
    x2.ECHO_BOUND, x2.KERNEL_BOUND, x2.CHUNK_GAP = 1.5, 20.0, 0.001
    x2.INTERRUPT_BOUND = 1.0
    test_check()
    test_start_lines()
    test_ssh()
    with tempfile.TemporaryDirectory(prefix="x2_uboot_console.") as tmp:
        test_sessions(tmp)
        test_cli(tmp)
    print("x2_uboot_console selftest: %d checks, %d failed: %s" % (nchecks, len(fails), "FAIL" if fails else "PASS"))
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
