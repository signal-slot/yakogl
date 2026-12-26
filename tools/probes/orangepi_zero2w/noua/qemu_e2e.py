#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The no-UART route end to end in QEMU's virt machine: a real U-Boot runs
fixup.cmd as it is, `go` starts the image, the image ends, the machine is reset
in the watchdog's place, U-Boot runs fixup.cmd again, and noua_log.py reads the
region out of the guest's memory.

usage: qemu_e2e.py --uboot <u-boot.bin> --image <zephyr.bin> [--mkimage <mkimage>]
           [--verdict <text>] [--expect-line <text>]... [--slow]

--uboot: U-Boot's qemu_arm64_defconfig (or Debian's u-boot-qemu). --image: an
orangepi_zero2w image built with qemu_virt.overlay. --slow adds the watchdog
trial, which waits out its 40 s because virt has no such watchdog. The scratch
files are made in a temporary directory beside the image.

What QEMU stands in for: the RTC words are a page of its RAM, which it keeps
over a reset; virt has no such watchdog, so the reset is the monitor's
system_reset once the image has said that it halted. So this proves the script,
the image's half and the reader, and nothing about the board's DRAM, RTC or
watchdog.
"""
import argparse
import os
import re
import shutil
import socket
import struct
import subprocess
import sys
import tempfile
import time
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import noua_log  # noqa: E402

RTC = 0x64100100
PROMPT = b"\n=> "
RUN = 0x2B1D0001
SETUP = (
    "setenv yk_gp4 0x64100110; setenv yk_gp5 0x64100114; setenv yk_gp6 0x64100118; setenv yk_gp7 0x6410011c",
    "setenv yk_wctl 0x64100200; setenv yk_wcfg 0x64100204; setenv yk_wmod 0x64100208",
    "setenv devtype virtio; setenv devnum 0; setenv prefix /boot/",
    # what Armbian's script has done by the time it runs the hook
    "fdt move ${fdtcontroladdr} 0x4fa00000 0x200000",
    "fdt mknode / reserved-memory; fdt set /reserved-memory '#address-cells' <2>",
    "fdt set /reserved-memory '#size-cells' <2>; fdt set /reserved-memory ranges",
)


def script_image(text):
    """A legacy U-Boot script image, as `mkimage -A arm -T script -C none`."""
    data = struct.pack(">II", len(text), 0) + text
    head = struct.pack(">7I4B32s", 0x27051956, 0, 0, len(data), 0, 0, zlib.crc32(data), 5, 2, 6, 0, b"")
    return head[:4] + struct.pack(">I", zlib.crc32(head)) + head[8:] + data


class Guest:
    def __init__(self, work, uboot, disk):
        # a socket's path is at most 107 bytes: QEMU makes it relative to its
        # directory, and this side opens it through that directory's descriptor
        self.dir = os.open(work, os.O_PATH)
        self.mon_path = "/proc/self/fd/%d/mon" % self.dir
        self.work = work
        self.log = b""
        self.p = subprocess.Popen(
            ["qemu-system-aarch64", "-M", "virt,virtualization=on,gic-version=2", "-cpu", "cortex-a53", "-m", "1G",
             "-display", "none", "-nic", "none", "-serial", "stdio", "-monitor", "unix:mon,server,nowait",
             "-bios", os.path.abspath(uboot), "-drive", "if=none,id=d,format=raw,file=%s" % disk, "-device", "virtio-blk-device,drive=d"],
            stdin=subprocess.PIPE, stdout=subprocess.PIPE, cwd=work)
        os.set_blocking(self.p.stdout.fileno(), False)

    def wait(self, what, seconds=30):
        """Everything up to and including `what` that was not waited for yet."""
        end = time.monotonic() + seconds
        while what not in self.log:
            got = self.p.stdout.read()
            if got:
                self.log += got
            elif time.monotonic() > end or self.p.poll() is not None:
                raise RuntimeError("no %r in:\n%s" % (what, self.log.decode("utf-8", "replace")))
            else:
                time.sleep(0.02)
        cut = self.log.index(what) + len(what)
        out, self.log = self.log[:cut], self.log[cut:]
        return out.decode("utf-8", "replace")

    def send(self, line):
        self.p.stdin.write(line.encode() + b"\n")
        self.p.stdin.flush()

    def cmd(self, line, seconds=30):
        self.send(line)
        return self.wait(PROMPT, seconds)

    def boot(self):
        self.wait(b"Hit any key")
        self.send("")
        self.wait(PROMPT)
        self.cmd("")
        for line in SETUP:
            self.cmd(line)

    def monitor(self, line):
        with socket.socket(socket.AF_UNIX) as s:
            s.connect(self.mon_path)
            s.settimeout(10)
            s.recv(4096)
            s.sendall(line + b"\n")
            seen = b""
            while seen.count(b"(qemu)") < 1:
                seen += s.recv(4096)

    def memory(self, addr, size):
        path = os.path.join(self.work, "mem")
        if os.path.exists(path):
            os.unlink(path)
        self.monitor(b'pmemsave 0x%x 0x%x "mem"' % (addr, size))
        for _ in range(100):
            if os.path.exists(path) and os.path.getsize(path) == size:
                break
            time.sleep(0.05)
        with open(path, "rb") as f:
            return f.read()

    def close(self):
        self.p.kill()
        self.p.wait()
        os.close(self.dir)


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--uboot", required=True)
    p.add_argument("--image", required=True)
    p.add_argument("--mkimage")
    p.add_argument("--expect-line", action="append", default=[])
    p.add_argument("--verdict", default="the image reports PASS", help="what the image's run must end with")
    p.add_argument("--slow", action="store_true")
    a = p.parse_args()
    work = tempfile.mkdtemp(prefix="noua.", dir=os.path.dirname(os.path.abspath(a.image)))
    failed = 0

    def check(name, ok, detail=""):
        nonlocal failed
        failed += not ok
        print("%s  %s%s" % ("ok  " if ok else "FAIL", name, "" if ok or not detail else "\n" + detail))

    try:
        boot = os.path.join(work, "root", "boot", "yakogl")
        os.makedirs(boot)
        shutil.copy(a.image, os.path.join(boot, "zephyr.bin"))
        cmd = os.path.join(HERE, "fixup.cmd")
        scr = os.path.join(work, "root", "boot", "fixup.scr")
        if a.mkimage:
            subprocess.run([a.mkimage, "-C", "none", "-A", "arm", "-T", "script", "-d", cmd, scr],
                           check=True, stdout=subprocess.DEVNULL)
        else:
            with open(cmd, "rb") as f, open(scr, "wb") as g:
                g.write(script_image(f.read()))
        disk = os.path.join(work, "disk")
        subprocess.run(["mkfs.ext4", "-q", "-d", os.path.join(work, "root"), disk, "64M"], check=True)

        g = Guest(work, a.uboot, disk)
        hook = "load virtio 0 0x45000000 /boot/fixup.scr && source 0x45000000"
        node = "fdt print /reserved-memory"

        def arm(token):
            g.cmd("mw.l 0x64100100 0 0x10; mw.l 0x64100114 0x%x; mw.l 0x64100110 0x%x" % (RUN, token))

        def read(expect):
            # after the reset: Linux's boot is where the hook runs again
            g.boot()
            text = g.cmd(hook)
            tree = g.cmd(node)
            rc, line, report, console = noua_log.judge(g.memory(0x64000000, noua_log.REGION), g.memory(RTC, 32), expect)
            return rc, line, "\n".join([text, tree, *report, line]), console, tree

        try:
            g.boot()
            g.cmd("mw.l 0x64100100 0 0x10; mw.l 0x64000000 0x5a5a5a5a 0xc000")
            text = g.cmd(hook)
            quiet = not re.search(r"[Uu]nknown|rror|yntax|noua:", text)
            region = g.memory(0x64000000, noua_log.REGION)
            check("without a token and a run nothing is written and no node is made",
                  quiet and region == b"\x5a" * len(region) and "yakogl" not in g.cmd(node), text)

            arm(0x594B0001)
            g.send(hook)
            first = g.wait(b"the SoC watchdog ends the run within 16000 ms", 60)
            time.sleep(0.5)
            check("run: the image stays halted", b"Hit any key" not in g.log and g.p.poll() is None)
            g.monitor(b"system_reset")
            rc, line, detail, console, tree = read("run")
            check("run: %s" % line, a.verdict in line, first + detail)
            check("run: the region is a no-map nvmem-rmem node of 192 KiB",
                  'compatible = "nvmem-rmem"' in tree and "no-map" in tree
                  and re.search(r"reg = <0x0+ 0x64000000 0x0+ 0x0*30000>", tree) is not None, tree)
            uart = first[first.find("## Starting application"):].replace("\r", "")
            early = [x for x in console.splitlines() if x and x not in uart]
            check("run: every line of the RAM log is on the UART too", console != "" and not early, "\n".join(early))
            for want in a.expect_line:
                check("run: the log has %r" % want, want in console, console)

            again = g.cmd(hook)
            check("the next boot does not run the image again", "Starting application" not in again, again)

            arm(0x594B0002)
            g.send(hook)
            g.wait(b"resetting")
            rc, line, detail, _, _ = read("reset")
            check("reset: %s" % line, rc == 0, detail)

            g.cmd("setenv prefix /none/")
            arm(0x594B0001)
            text = g.cmd(hook)
            g.cmd("setenv prefix /boot/")
            text += g.cmd("load virtio 0 0x45000000 /boot/fixup.scr; md.l 0x64100110 4; md.l 0x64100208 1")
            rc, line, _, _ = noua_log.judge(g.memory(0x64000000, noua_log.REGION), g.memory(RTC, 32), "run")
            wmod = struct.unpack("<I", g.memory(0x64100208, 4))[0]
            check("a missing image: %s, the watchdog off again" % line, rc == 1 and "did not load" in line and wmod == 0, text)

            if a.slow:
                arm(0x594B0003)
                text = g.cmd(hook, 90)
                rc, line, _, _ = noua_log.judge(g.memory(0x64000000, noua_log.REGION), g.memory(RTC, 32), "wdt")
                check("wdt, no watchdog here: %s" % line, rc == 1 and "did not reset" in line, text)
        finally:
            g.close()
    finally:
        shutil.rmtree(work)
    print("qemu_e2e: %d failed" % failed)
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
