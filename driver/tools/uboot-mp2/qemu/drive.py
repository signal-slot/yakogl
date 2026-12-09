#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Console side of run.sh (README.md in this directory).

    drive.py --qemu QEMU --uboot U-BOOT.BIN --disk DISK --env ENV --tftp DIR
             --mem SIZE --logs DIR [--big-tftp]

Boots QEMU's virt machine with U-Boot once per case, stops autoboot, reads
"printenv", types the case's line (the DK console runner's typed line, the
same text), reads "printenv" again and powers off. Before the cases one boot
stores the environment (the only saveenv of the test); after them one boot
reads it back. Prints one line per check and the summary
"run.sh: N ok, M failed" last; exit 0 only when nothing failed.
"""
import argparse
import hashlib
import os
import re
import select
import subprocess
import sys
import time

PROMPT = re.compile(rb"\n=> ")
STOP = re.compile(rb"Hit any key to stop autoboot")
# run.sh: long.bin has image_size 0xff00000 (255 MiB, in the 256 MiB window);
# on the SD card it holds 32 MiB of data, over TFTP 255 MiB (sparse).
LONG_MIB = {"mmc": 32, "net": 255}
LOAD = "0xa0000000"
WINDOW = "0x10000000"
UNDO = "mp2z: undo: nothing persistent; run bootcmd boots ST Linux"
STOCK_BOOTCMD = "echo mp2q: stock bootcmd ran"   # build-uboot.sh's BOOTCOMMAND
BACK = ["mp2z: back to bootcmd", "mp2q: stock bootcmd ran"]
RAN = [
    "mp2z: go " + LOAD,
    "## Starting application at 0xA0000000 ...",
    "mp2q: image ran at its link address 0xa0000000",
    "## Application terminated, rc = 0x0",
    "mp2z: the image returned",
]
# U-Boot's own variables that a load, dhcp or tftp sets in RAM; the scripts'
# mp2z_* are RAM-only by contract. Nothing else may differ after a case.
SIDE_EFFECT = {"filesize", "fileaddr"}
NET_SIDE_EFFECT = {"ethact", "ipaddr", "netmask", "gatewayip", "serverip", "dnsip",
                   "dnsip2", "domain", "hostname", "bootfile", "ntpserverip"}

MMC = ("load mmc 0:2 ${scriptaddr} /yakogl/mp2-mmc.scr && source ${scriptaddr}; "
       "echo mp2z: back to bootcmd; run bootcmd")
NET = ("setenv autoload no; dhcp; tftpboot ${scriptaddr} 10.0.2.2:mp2-net.scr && "
       "source ${scriptaddr}; echo mp2z: back to bootcmd; run bootcmd")


def mmc_case(name, prefix, expect):
    return dict(name=name, route="mmc", line=prefix + MMC, expect=expect)


def net_case(name, prefix, expect):
    return dict(name=name, route="net", line=prefix + NET, expect=expect)


def cases(big_tftp):
    mmc_head = [UNDO]
    p = "setenv mp2z_dev 0; setenv mp2z_part 2; "

    def mmc_at(f):
        return mmc_head + ["mp2z: mmc 0:2 %s -> %s" % (f, LOAD)]

    out = [
        mmc_case("mmc-ok", p, mmc_at("/yakogl/mp2z.bin") + [
            "mp2z: loaded 1000 bytes at %s, RAM footprint 0x2000 of the %s-byte window" % (LOAD, WINDOW),
        ] + RAN + BACK),
        mmc_case("mmc-missing", p + "setenv mp2z_file /yakogl/missing.bin; ",
                 mmc_at("/yakogl/missing.bin") + [
                     "mp2z: refused: /yakogl/missing.bin not found on mmc 0:2"] + BACK),
        mmc_case("mmc-file-above-window", p + "setenv mp2z_file /yakogl/big.bin; ",
                 mmc_at("/yakogl/big.bin") + [
                     "mp2z: refused: file 10000001 bytes, above the %s-byte window" % WINDOW] + BACK),
        mmc_case("mmc-image-size-above-window", p + "setenv mp2z_file /yakogl/bigimg.bin; ",
                 mmc_at("/yakogl/bigimg.bin") + [
                     "mp2z: refused: the image takes 0x10000001 bytes of RAM (header image_size), "
                     "above the %s-byte window" % WINDOW] + BACK),
        mmc_case("mmc-no-magic", p + "setenv mp2z_file /yakogl/nomagic.bin; ",
                 mmc_at("/yakogl/nomagic.bin") + [
                     "mp2z: refused: no ARM64 Image magic at byte 56 of the loaded file"] + BACK),
        mmc_case("mmc-no-part", "setenv mp2z_dev 0; ", mmc_head + [
            "mp2z: refused: mp2z_part (the bootfs partition number) is not set"] + BACK),
    ]
    q = "setenv mp2z_server 10.0.2.2; "

    def net_at(f):
        return [UNDO, "mp2z: tftp 10.0.2.2:%s -> %s" % (f, LOAD)]

    out += [
        net_case("net-ok", q, net_at("mp2z.bin") + [
            "mp2z: loaded 1000 bytes at %s, RAM footprint 0x2000 of the %s-byte window" % (LOAD, WINDOW),
        ] + RAN + BACK),
        net_case("net-missing", q + "setenv mp2z_file missing.bin; ", net_at("missing.bin") + [
            "mp2z: refused: tftpboot failed"] + BACK),
        net_case("net-image-size-above-window", q + "setenv mp2z_file bigimg.bin; ",
                 net_at("bigimg.bin") + [
                     "mp2z: refused: the image takes 0x10000001 bytes of RAM (header image_size), "
                     "above the %s-byte window" % WINDOW] + BACK),
        net_case("net-no-server", "", [UNDO, "mp2z: refused: mp2z_server is not set"] + BACK),
    ]
    if big_tftp:
        out.append(net_case("net-file-above-window", q + "setenv mp2z_file big.bin; ",
                            net_at("big.bin") + [
                                "mp2z: refused: file 10000001 bytes, above the %s-byte window" % WINDOW]
                            + BACK))
    return out


# A case whose console timed out or ended prints this many of its last console
# lines under its FAIL line: the log file stays in the run directory on the
# host, so the row's output is the only evidence a CI run keeps.
CONSOLE_TAIL = 40


def console_tail(buf, log, n=CONSOLE_TAIL):
    """The last N lines of console output BUF (bytes), framed by the log's path."""
    lines = buf.decode(errors="replace").replace("\r", "").split("\n")
    if lines[-1] == "":
        lines.pop()
    shown = lines[-n:]
    return (["---- last %d of %d console line(s) of %s" % (len(shown), len(lines), log)]
            + ["| " + s for s in shown]
            + ["---- end of %s" % log])


class Qemu:
    def __init__(self, argv, log_path):
        self.log = open(log_path, "wb")
        self.p = subprocess.Popen(argv, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.STDOUT)
        self.buf = b""
        self.pos = 0

    def expect(self, pat, timeout):
        end = time.monotonic() + timeout
        fd = self.p.stdout.fileno()
        while True:
            m = pat.search(self.buf, self.pos)
            if m:
                self.pos = m.end()
                return m
            left = end - time.monotonic()
            if left <= 0:
                raise TimeoutError("no %r within %ds" % (pat.pattern, timeout))
            r, _, _ = select.select([fd], [], [], min(left, 1.0))
            if r:
                chunk = os.read(fd, 65536)
                if not chunk:
                    raise EOFError("QEMU exited (rc %r)" % self.p.wait())
                self.buf += chunk
                self.log.write(chunk)
                self.log.flush()

    def send(self, text):
        self.p.stdin.write(text.encode())
        self.p.stdin.flush()

    def cmd(self, line, timeout=60):
        """Types LINE, returns its output lines (the echo dropped)."""
        start = len(self.buf)
        self.pos = max(self.pos, start)
        self.send(line + "\r")
        m = self.expect(PROMPT, timeout)
        text = self.buf[start:m.start()].decode(errors="replace").replace("\r", "")
        return text.split("\n")[1:]

    def boot(self):
        self.expect(STOP, 120)
        self.send(" ")
        self.expect(PROMPT, 20)

    def cut(self):
        """Power cut: SIGKILL, no poweroff, no flush. Keeps what was printed."""
        self.p.kill()
        self.p.wait()
        rest = self.p.stdout.read()
        self.buf += rest
        self.log.write(rest)

    def close(self):
        if self.p.poll() is None:
            try:
                self.send("poweroff\r")
                self.p.wait(10)
            except (OSError, subprocess.TimeoutExpired):
                self.p.kill()
                self.p.wait()
        self.log.close()


def typed(q, line):
    """Types LINE without waiting for the prompt."""
    q.pos = max(q.pos, len(q.buf))
    q.send(line + "\r")


# The load window must be at least this wide (seconds) for a cut to be
# meaningful; the cut waits at most a quarter of the measured window.
MIN_WINDOW = 3.0
THROTTLE = 4 << 20   # SD read bytes per second in the window and cut boots
# The net route's floor in the same boots: QEMU holds every packet of the user
# network and releases them once per NET_TICK_US (filter-buffer). tftpboot is
# lock-step, one TFTP_BLOCK-byte block per ACK (CONFIG_TFTP_BLOCKSIZE=1468,
# CONFIG_TFTP_WINDOWSIZE=1 in build-uboot.sh's U-Boot): each ACK waits for a
# release and releases are at least one tick apart, so a block takes at least
# one tick whatever the host: long.bin's 182,143 blocks take 6.0 s or more.
NET_TICK_US = 33
TFTP_BLOCK = 1468


def cutoff_cases(big_tftp):
    """Power cuts: (name, typed line, regex to cut on, seconds to wait after it,
    route of the long image whose measured load window follows the regex and
    bounds the wait, whether the cut must land inside that load).

    Every cut loads the long image: between the regex and "mp2z: loaded" lies
    its load window, which has a floor on any host (THROTTLE, NET_TICK_US), so
    the kill comes before the load ends and before go however late this
    reader sees the regex. A small image would take the script from the undo
    line to go in milliseconds, a race with this reader that no host speed
    decides."""
    mmc = "setenv mp2z_dev 0; setenv mp2z_part 2; setenv mp2z_file /yakogl/long.bin; "
    net = "setenv mp2z_server 10.0.2.2; setenv mp2z_file long.bin; "
    out = [
        # Kill as soon as the undo line is out, before or as the load starts.
        ("cut-mmc-after-undo", mmc + MMC, re.escape(UNDO), 0, "mmc", False),
        ("cut-net-after-undo", net + NET, re.escape(UNDO), 0, "net", False),
        # Kill while ext4load reads the image.
        ("cut-mmc-during-load", mmc + MMC, r"mp2z: mmc 0:2 /yakogl/long\.bin", 0.1, "mmc", True),
        # Kill while tftpboot is receiving (its progress hashes).
        ("cut-net-during-load", net + NET, r"#####", 0.2, "net", True),
    ]
    return out


def printenv(q):
    env = {}
    for ln in q.cmd("printenv"):
        if ln.startswith("Environment size:") or "=" not in ln:
            continue
        k, v = ln.split("=", 1)
        env[k] = v
    return env


ENV_PART = 512 * 1024   # the DK's u-boot-env partition: the runner's dd reads this much


def dd_read(path):
    """The runner's read, `dd if=DEV bs=64k` of the 512 KiB partition (here the
    start of the env pflash file), by the real dd."""
    return subprocess.run(["dd", "if=" + path, "bs=64k", "count=%d" % (ENV_PART // 65536),
                           "status=none"], check=True, stdout=subprocess.PIPE).stdout


def env_parse(uenv, image, size, tmp):
    """tools/uboot_env.py as the runner calls it (`check`, then `print`), with
    this build's layout (one copy at 0, ENV_SIZE bytes) in place of the DK's
    redundant pair. Returns (check rc, check text, {name: value} or None)."""
    with open(tmp, "wb") as f:
        f.write(image)
    lay = ["--size", hex(size), "--offset", "0"]
    c = subprocess.run([sys.executable, "-I", uenv] + lay + ["check", tmp],
                       stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
    pr = subprocess.run([sys.executable, "-I", uenv] + lay + ["print", tmp],
                        stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    env = {}
    for ln in pr.stdout.split("\n"):
        if "=" in ln:
            k, v = ln.split("=", 1)
            env[k] = v
    return c.returncode, c.stdout, env if pr.returncode == 0 else None


def sha(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for b in iter(lambda: f.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


def main():
    ap = argparse.ArgumentParser()
    for a in ("qemu", "uboot", "disk", "env", "tftp", "mem", "logs", "uboot-env"):
        ap.add_argument("--" + a, required=True)
    ap.add_argument("--big-tftp", action="store_true")
    a = ap.parse_args()
    def qemu_argv(throttle=0, net_tick_us=0):
        sd = "if=none,id=sd0,format=raw,file=" + a.disk
        if throttle:
            sd += ",throttling.bps-read=%d" % throttle
        net = []
        if net_tick_us:
            net = ["-object", "filter-buffer,id=f0,netdev=n0,queue=all,interval=%d" % net_tick_us]
        return [a.qemu, "-machine", "virt", "-cpu", "cortex-a57", "-m", a.mem,
            "-display", "none", "-serial", "stdio", "-monitor", "none", "-no-reboot",
            "-bios", a.uboot,
            "-drive", "if=pflash,unit=1,format=raw,file=" + a.env,
            "-device", "sdhci-pci",
            "-drive", sd,
            "-device", "sd-card,drive=sd0",
            "-netdev", "user,id=n0,tftp=" + a.tftp,
            "-device", "e1000,netdev=n0"] + net
    argv = qemu_argv()
    # The load-window and power-cut boots, where each route's window has a
    # floor whatever the host. The SD card is read at THROTTLE: long.bin is
    # 32 MiB of real data (not holes) in the image, at least 8 s. The user
    # network releases packets once per NET_TICK_US: at least net_floor s.
    cut_argv = qemu_argv(THROTTLE, NET_TICK_US)
    net_floor = os.path.getsize(os.path.join(a.tftp, "long.bin")) // TFTP_BLOCK * NET_TICK_US / 1e6
    res = {"ok": 0, "failed": 0}

    def check(name, cond, detail=""):
        res["ok" if cond else "failed"] += 1
        print("%s %s%s" % ("ok  " if cond else "FAIL", name,
                           "" if cond or not detail else ": " + detail), flush=True)

    def console_failed(name, q, e):
        """The FAIL line of a console that timed out or ended, then its tail."""
        check(name + ": console", False, "%s (log %s)" % (e, q.log.name))
        for line in console_tail(q.buf, q.log.name):
            print(line, flush=True)

    def session(name, body, argv=argv):
        q = Qemu(argv, os.path.join(a.logs, name + ".log"))
        try:
            q.boot()
            return body(q)
        except (TimeoutError, EOFError) as e:
            console_failed(name, q, e)
            return None
        finally:
            q.close()

    # The stored environment: one saveenv, here and nowhere else.
    setup_size = []

    def setup(q):
        q.cmd("saveenv")
        # "Environment size: N/M bytes": M is ENV_SIZE less the 4-byte CRC
        env = {}
        for ln in q.cmd("printenv"):
            m = re.match(r"Environment size: (\d+)/(\d+) bytes", ln)
            if m:
                setup_size.append(int(m.group(2)) + 4)
            elif "=" in ln:
                k, v = ln.split("=", 1)
                env[k] = v
        return env
    setup_env = session("setup", setup) or {}
    env_sha, disk_sha = sha(a.env), sha(a.disk)

    # The DK runner reads the stored environment by dd and tools/uboot_env.py
    # (tools/board-stm32mp2-uboot.sh env_read). The same read here, on what
    # this U-Boot stored: dd bs=64k of 512 KiB, `check`, `print`; it must say
    # what U-Boot's own printenv said. The layout options are this build's
    # (one copy of ENV_SIZE at the start of the pflash), not the DK's
    # redundant 0x2000 pair (README.md, "The dd read").
    dd0 = dd_read(a.env)
    parsed0 = None
    check("envdd: ENV_SIZE read from printenv", len(setup_size) == 1 and setup_size[0] > 4,
          repr(setup_size))
    if len(setup_size) == 1:
        tmp = os.path.join(a.logs, "envdd.bin")
        rc0, txt0, parsed0 = env_parse(a.uboot_env, dd0, setup_size[0], tmp)
        check("envdd: dd read is 512 KiB", len(dd0) == ENV_PART, str(len(dd0)))
        check("envdd: uboot_env.py check accepts the stored copy", rc0 == 0, txt0.strip())
        check("envdd: uboot_env.py print has variables", bool(parsed0) and len(parsed0) > 5)
        pe = parsed0 or {}
        check("envdd: uboot_env.py print = U-Boot printenv (every variable and value)",
              pe == setup_env and bool(setup_env),
              "differs in " + ", ".join(sorted(k for k in set(pe) | set(setup_env)
                                               if pe.get(k) != setup_env.get(k))))
        check("envdd: the stored bootcmd is the stock one", pe.get("bootcmd") == STOCK_BOOTCMD,
              repr(pe.get("bootcmd")))
        bad = bytearray(dd0)
        bad[8] ^= 1   # a flipped bit in the data: the CRC must catch it
        rcb, _, _ = env_parse(a.uboot_env, bytes(bad), setup_size[0], tmp)
        check("envdd: uboot_env.py check rejects a flipped byte", rcb != 0)
    first = {}

    for c in cases(a.big_tftp):
        def body(q, c=c):
            before = printenv(q)
            out = q.cmd(c["line"], timeout=120)
            after = printenv(q)
            return before, out, after, q.buf
        got = session(c["name"], body)
        if got is None:
            continue
        before, out, after, raw = got
        first = first or before
        n = c["name"]
        check(n + ": stored environment read (no bad CRC)", b"bad CRC" not in raw)
        seq = [ln for ln in out if ln.startswith(("mp2z: ", "mp2q: ", "## Starting", "## Application"))]
        check(n + ": console lines in order", seq == c["expect"],
              "\n  got:    %r\n  expect: %r" % (seq, c["expect"]))
        went = any(ln.startswith("## Starting application") for ln in out)
        check(n + (": go reached" if "mp2z: go " + LOAD in c["expect"] else ": go not reached"),
              went == ("mp2z: go " + LOAD in c["expect"]))
        allowed = SIDE_EFFECT | (NET_SIDE_EFFECT if c["route"] == "net" else set())
        keys = set(before) | set(after)
        diff = sorted(k for k in keys if before.get(k) != after.get(k))
        bad = [k for k in diff if not k.startswith("mp2z_") and k not in allowed]
        # The typed net line's own "setenv autoload no" (not the script's).
        if c["route"] == "net" and "autoload" in bad and after.get("autoload") == "no" \
                and "autoload" not in before:
            bad.remove("autoload")
        check(n + ": printenv after = before (but mp2z_* and U-Boot's load/net variables)",
              not bad, "changed: " + ", ".join("%s %r -> %r" % (k, before.get(k), after.get(k))
                                               for k in bad))
        check(n + ": no saveenv", b"Saving Environment" not in raw)
        check(n + ": stored environment unchanged", sha(a.env) == env_sha)
        check(n + ": disk unchanged", sha(a.disk) == disk_sha)

    # A fresh boot reads back the same environment the first case started from.
    final = session("final", printenv)
    if final is not None:
        check("final: printenv after a reset = printenv of the first case",
              final == first and bool(first),
              "differs in " + ", ".join(sorted(k for k in set(final) | set(first)
                                               if final.get(k) != first.get(k))))
    # The load window: one uncut load of the long image per route, timed from
    # the cut marker to "mp2z: loaded". The cuts wait at most a quarter of it.
    windows = {}
    for route, line, mark in (("mmc", "setenv mp2z_dev 0; setenv mp2z_part 2; setenv mp2z_file "
                               "/yakogl/long.bin; " + MMC, r"mp2z: mmc 0:2 /yakogl/long\.bin"),
                              ("net", "setenv mp2z_server 10.0.2.2; setenv mp2z_file long.bin; " + NET,
                               r"#####")):
        def calib(q, line=line, mark=mark):
            typed(q, line)
            q.expect(re.compile(mark.encode()), 120)
            t0 = time.monotonic()
            q.expect(re.compile(rb"mp2z: loaded "), 300)
            return time.monotonic() - t0
        w = session("window-" + route, calib, cut_argv)
        if w is not None:
            windows[route] = w
            print("load window %s: %.1f s (%d MiB file)" % (route, w, LONG_MIB[route]), flush=True)
            check("window-" + route + ": load window at least %.0f s" % MIN_WINDOW, w >= MIN_WINDOW,
                  "%.2f s" % w)
            if route == "net":
                # Under the floor: the packet tick did not hold the transfer
                # (another block size, a windowed transfer, no filter).
                check("window-net: load window at least its floor, %.1f s" % net_floor,
                      w >= net_floor >= 2 * MIN_WINDOW, "%.2f s" % w)
    # Power cuts: the stored environment must come out of each unchanged.
    for name, line, pat, wait, route, inside in cutoff_cases(a.big_tftp):
        if route not in windows:
            check(name + ": load window measured", False)
            continue
        wait = min(wait, windows[route] / 4)
        q = Qemu(cut_argv, os.path.join(a.logs, name + ".log"))
        try:
            q.boot()
            typed(q, line)
            q.expect(re.compile(pat.encode()), 120)
            time.sleep(wait)
            done = b"mp2z: loaded " in q.buf   # the load finished before the cut
            q.cut()
            raw = q.buf.decode(errors="replace")
            if inside:
                # The phase: the load had started (the marker matched) and had
                # not finished; the kill left no "loaded" or "go" behind.
                check(name + ": cut landed inside the load", not done
                      and "mp2z: loaded" not in raw and "mp2z: go " not in raw,
                      "the load finished before the cut (window %.1f s)" % windows[route])
            check(name + ": undo line printed before the cut", UNDO in raw)
            check(name + ": cut before go", "mp2z: go " not in raw and "## Starting" not in raw
                  and "mp2z: loaded" not in raw)
            check(name + ": stored environment unchanged after the cut", sha(a.env) == env_sha)
            check(name + ": disk unchanged after the cut", sha(a.disk) == disk_sha)
        except (TimeoutError, EOFError) as e:
            console_failed(name, q, e)
            q.close()
            continue
        q.log.close()
        back = session(name + "-reboot", lambda q: (printenv(q), q.buf))
        if back is None:
            continue
        env, rawb = back
        check(name + ": reboot read the stored environment (no bad CRC)", b"bad CRC" not in rawb)
        diff = sorted(k for k in set(env) | set(setup_env)
                      if env.get(k) != setup_env.get(k)
                      and not k.startswith("mp2z_") and k not in SIDE_EFFECT)
        check(name + ": printenv after the reboot = setup printenv", not diff,
              "differs in " + ", ".join(diff))
        check(name + ": bootcmd is the stock value", env.get("bootcmd") == STOCK_BOOTCMD
              and env.get("bootcmd") == setup_env.get("bootcmd"), repr(env.get("bootcmd")))
        check(name + ": stored environment unchanged after the reboot", sha(a.env) == env_sha)
        if parsed0 is not None:
            ddn = dd_read(a.env)
            rcn, _, parsedn = env_parse(a.uboot_env, ddn, setup_size[0],
                                        os.path.join(a.logs, "envdd.bin"))
            check(name + ": dd of the stored environment byte-identical to the setup's", ddn == dd0)
            check(name + ": dd + uboot_env.py read after the cut = before (check ok, same variables)",
                  rcn == 0 and parsedn == parsed0)

    print("run.sh: %d ok, %d failed" % (res["ok"], res["failed"]))
    return 0 if res["failed"] == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
