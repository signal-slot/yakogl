#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Self-test of tools/x2_uboot_console.py without a board.

A fake TCP bridge (a local socket) plays a U-Boot transcript: bootdelay 0 and
1, a missed prompt, a refused command and the final `boot`. Every session path
must end with `boot` sent or with no command sent at all; a write command is
refused before any byte is sent (the bridge sees no connection).

usage: tools/x2_uboot_console_selftest.py
"""
import contextlib
import io
import os
import socket
import sys
import tempfile
import threading
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import x2_uboot_console as tool  # noqa: E402

FAILS = []
QUAD = ".".join(["10", "1", "2", "3"])   # built, so the file holds no dotted quad


def check(name, ok, extra=""):
    print(("ok   " if ok else "FAIL ") + name + ((" " + extra) if extra and not ok else ""))
    if not ok:
        FAILS.append(name)


class Bridge:
    """mode: 'bootdelay1' | 'bootdelay0' | 'missed' | 'nolinux'"""

    def __init__(self, mode):
        self.mode = mode
        self.srv = socket.socket()
        self.srv.bind(("127.0.0.1", 0))
        self.srv.listen(1)
        self.port = self.srv.getsockname()[1]
        self.got = bytearray()
        self.connections = 0
        self.t = threading.Thread(target=self.run, daemon=True)
        self.t.start()

    def addr(self):
        return "127.0.0.1:%d" % self.port

    def out(self, c, text, gap=0.0):
        c.sendall(text.encode())
        time.sleep(gap)

    def run(self):
        self.srv.settimeout(10)
        try:
            c, _ = self.srv.accept()
        except OSError:
            return
        self.connections += 1
        c.settimeout(0.05)
        try:
            self.play(c)
        except OSError:
            pass
        finally:
            c.close()

    def recv(self, c):
        try:
            d = c.recv(256)
        except socket.timeout:
            return b""
        if not d:
            raise OSError
        self.got += d
        return d

    def linux(self, c):
        self.out(c, "Starting kernel ...\r\nLinux version 6\r\nBase OS\r\narmadillo login: ")

    def play(self, c):
        if self.mode == "missed":
            time.sleep(0.3)
            self.linux(c)
            time.sleep(2)
            return
        self.out(c, "U-Boot 2020.04-at30 (Dec 01 2026)\r\nNet:   eth0\r\n", 0.2)
        if self.mode == "bootdelay1":
            self.out(c, "Hit any key to stop autoboot:  1 \r\n")
        else:
            self.out(c, "Hit any key to stop autoboot:  0 \r\n")
        end = time.monotonic() + 3
        while time.monotonic() < end and not self.recv(c):
            pass
        if not self.got:
            self.linux(c)
            return
        self.out(c, "=> ")
        line = bytearray()
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline:
            d = self.recv(c)
            for b in d:
                if b == 0x03 or (b == 0x20 and not line):
                    continue
                if b == 0x0d:
                    cmd = line.decode()
                    line.clear()
                    self.out(c, cmd + "\r\n")
                    if cmd == "boot" or cmd.startswith("go "):
                        self.out(c, "Booting...\r\n", 0.2)
                        if self.mode != "nolinux":
                            self.linux(c)
                            time.sleep(0.3)
                        return
                    self.out(c, "reply to %s: root@x ip %s\r\n=> " % (cmd.split()[0], QUAD))
                else:
                    line.append(b)


def run(mode, cmds, **kw):
    br = Bridge(mode)
    rec = tempfile.mkdtemp(prefix="x2-console-")
    argv = ["--record", rec, "--addr", br.addr(), "--prompt-timeout", kw.get("pt", "3"),
            "--linux-wait", kw.get("lw", "3")]
    for ln in cmds:
        argv += ["--cmd", ln]
    out, err = io.StringIO(), io.StringIO()
    with contextlib.redirect_stdout(out), contextlib.redirect_stderr(err):
        code = tool.main(argv)
    time.sleep(0.2)
    return code, out.getvalue(), bytes(br.got), br, rec


def main():
    for mode in ("bootdelay1", "bootdelay0"):
        code, out, got, br, rec = run(mode, ["version", "mmc list", "md.l 40000000 4"])
        check(mode + " exit 0", code == 0, "%d %s" % (code, out))
        check(mode + " verdict ok", "verdict=ok" in out)
        lines = [x for x in got.replace(b"\x03", b"").replace(b" ", b"").split(b"\r") if x]
        check(mode + " commands in order, boot last",
              lines == [b"version", b"mmclist", b"md.l400000004", b"boot"], repr(lines))
        t = open(os.path.join(rec, "transcript.txt")).read()
        check(mode + " transcript redacted", QUAD not in t and "<addr>" in t)

    code, out, got, br, rec = run("bootdelay1", [])
    check("empty list sends only boot", code == 0 and got.replace(b"\x03", b"").strip(b" ") == b"boot\r", repr(got))

    code, out, got, br, rec = run("missed", ["version"])
    check("missed prompt exit 3", code == 3 and "verdict=no-prompt" in out, "%d %s" % (code, out))
    check("missed prompt sends no command", b"\r" not in got and b"boot" not in got, repr(got))

    code, out, got, br, rec = run("nolinux", ["version"], lw="1")
    check("linux not back: needs-person exit 4", code == 4 and "verdict=needs-person" in out, "%d %s" % (code, out))
    check("needs-person run still sent boot", got.rstrip().endswith(b"boot"), repr(got))

    for bad in ("setenv bootdelay 5", "saveenv", "mmc write 0 0 0 1", "mw 40000000 1", "mw.l 1 2",
                "env set a b", "env save", "editenv x", "mmc erase 0 1", "mmc swrite 1 2", "mmc partconf 0 1 1 0",
                "mmc bootbus 0 1 0 0", "mmc rst-function 0 1", "fuse prog 1 1 1", "nm 1", "mm 1", "cp 1 2 3",
                "i2c mw 50 0 1", "bootcount reset", "ums 0 mmc 0", "fastboot 0", "dfu 0 mmc 0", "run bootcmd",
                "version; setenv a b", "version && boot", "printenv > 1", "reset", "go 0x1000", "mmc dev 0 1; x",
                "mmc rescan", "btrfs load 1", "ext4write mmc 0 1 f 1"):
        br = Bridge("bootdelay1")
        rec = tempfile.mkdtemp(prefix="x2-console-")
        err = io.StringIO()
        with contextlib.redirect_stderr(err):
            code = tool.main(["--record", rec, "--addr", br.addr(), "--cmd", "version", "--cmd", bad])
        time.sleep(0.2)
        check("refused before any byte: " + bad, code == 2 and br.connections == 0 and not br.got)
    check("allow-list accepts read-only forms",
          all(tool.check_command(c) is None for c in
              ["version", "printenv", "printenv bootcmd", "help", "bdinfo", "mmc list", "mmc dev 2", "mmc dev 2 1",
               "mmc info", "mmc part", "ls mmc 2:1 /", "ext4ls mmc 2:1 /var", "fatls mmc 2:1", "btrfs ls mmc 2:1",
               "md.b 40000000 10", "md 1000", "coninfo", "iminfo 40480000"]))
    check("--start only go", tool.check_all([], "go 0x60000000") is None and tool.check_all([], "run x") is not None)
    br = Bridge("bootdelay1")
    rec = tempfile.mkdtemp(prefix="x2-console-")
    with contextlib.redirect_stdout(io.StringIO()):
        code = tool.main(["--record", rec, "--addr", br.addr(), "--start", "go 0x60000000",
                          "--prompt-timeout", "3", "--linux-wait", "3"])
    time.sleep(0.2)
    check("start mode types the go line, no boot", code == 0 and b"go0x60000000" in br.got.replace(b" ", b"") and b"boot" not in br.got)
    if FAILS:
        print("%d failed" % len(FAILS))
        return 1
    print("all ok")
    return 0


if __name__ == "__main__":
    sys.exit(main())
