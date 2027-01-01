#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
#
# Runs the capture library on the host against a fake galcore (fake_galcore.c)
# and a client that commits known words (commits.c), then the decode step on
# what was captured. Needs a C compiler (CC, default cc); no board, no driver.
#
# gate-row: row: host    vivante galcore-capture: copies a fake commit's words, changes nothing, decodes them
# gate-row: run: python3 tools/vivante/galcore-capture/selftest/selftest.py
import os
import struct
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
TOOL = os.path.dirname(HERE)
FIRST = [0x08020e02, 0x00000705, 0x00000c23, 0xdeadbeef, 0x48000000, 0x00000705, 0x18000000, 0xffffffff]
SECOND = [0x60040001, 0x00000006, 0x00000000, 0x00000000, 0x0c01fffe, 0x3f800000]
FIRST_TEXT = """\
0x03808 GL_SEMAPHORE_TOKEN 0x00000705
0x0380c GL_FLUSH_CACHE 0x00000c23
STALL        0x48000000 0x00000705
NOP          0x18000000
"""
SECOND_TEXT = """\
DRAW_INSTANCED 0x60040001 type=4 instances=1 vertices=6 start=0
0x3fff8 0x3fff8 0x3f800000 FIXP
"""
failures = 0


def check(what, good, detail=""):
    global failures
    print("%s %s" % ("ok   " if good else "FAIL ", what))
    if not good:
        failures += 1
        print(detail)


def block(words):
    return struct.pack("<%dI" % (len(words) + 1), len(words) * 4, *words)


def read(path):
    with open(path, "rb") as f:
        return f.read()


def decode(directory, *args):
    return subprocess.run([sys.executable, os.path.join(TOOL, "decode.py"), directory, *args],
                          capture_output=True, text=True)


def main():
    with tempfile.TemporaryDirectory(prefix="galcore-capture.") as tmp:
        def at(*names):
            return os.path.join(tmp, *names)

        cc = [os.environ.get("CC", "cc"), "-std=gnu11", "-O1", "-Wall", "-Wextra", "-Werror"]
        shared = ["-fPIC", "-shared"]
        # -no-pie: the client's addresses are the same in every run, so what the
        # device is given can be compared between runs
        for out, source, flags in (("capture.so", at(TOOL, "galcore_capture.c"), shared),
                                   ("fake.so", at(HERE, "fake_galcore.c"), shared),
                                   ("commits", at(HERE, "commits.c"), ["-no-pie", "-fno-pie"])):
            subprocess.run(cc + flags + ["-o", at(out), source, "-ldl", "-lpthread"], check=True)
        for name in ("galcore", "other"):
            open(at(name), "w").close()

        def run(name, capture, build="1190909", directory=True, **options):
            """(process, what the device was given, the files captured)"""
            out = at(name)
            os.makedirs(out, exist_ok=True)
            env = {k: v for k, v in os.environ.items() if not k.startswith("GALCORE_CAPTURE_")}
            env.update(LD_PRELOAD=" ".join(([at("capture.so")] if capture else []) + [at("fake.so")]),
                       FAKE_LOG=at(name + ".log"), FAKE_BUILD=build)
            env.update({"GALCORE_CAPTURE_" + k: v for k, v in options.items()})
            if directory:
                env["GALCORE_CAPTURE_DIR"] = out
            p = subprocess.run([at("commits"), at("galcore"), at("other")], env=env, capture_output=True, text=True)
            return p, read(at(name + ".log")), sorted(os.listdir(out))

        p, _, _ = run("plain", False)
        check("the client passes with the fake device alone", p.returncode == 0, p.stderr)

        p, _, files = run("all", True)
        check("every commit: the calls' results and the memory after them are the device's own",
              p.returncode == 0, p.stderr)
        want = {0: block(FIRST), 1: block(FIRST) + block(SECOND), 2: block(FIRST) + block(SECOND)}
        check("one piece, a list of pieces and a list of sub-commits are written out word for word",
              all(read(at("all", "commit-%06d.cs" % n)) == w for n, w in want.items()), files)
        d = decode(at("all"))
        check("an address that is not mapped is an error of the capture, not of the client",
              d.returncode == 1 and "commit 3 copy: Bad address" in d.stderr, d.stderr)
        check("the total is reported", "4 commits seen" in p.stderr, p.stderr)

        # What the device is given: the client checks its own memory after the
        # call, this is the same memory during it.
        given = []
        for name, capture in (("without", False), ("with", True)):
            given.append(run(name, capture)[1])
        check("the device is given the same bytes with the library and without",
              len(given[0]) > 0 and given[0] == given[1])

        p, _, files = run("window", True, SKIP="1", KEEP="1")
        check("SKIP and KEEP choose the commits", files == ["commit-000001.cs", "index.txt"], files)
        d = decode(at("window"))
        text = ("==== commit 1 sub 0 piece 0: 8 words, core 0 engine 0 ====\n" + FIRST_TEXT +
                "==== commit 1 sub 0 piece 1: 6 words, core 0 engine 0 ====\n" + SECOND_TEXT)
        check("the decode step names the state writes", d.returncode == 0 and d.stdout == text, d.stdout + d.stderr)
        index = read(at("window", "index.txt")).decode()
        check("the index has the GPU address of a piece's first word", " gpu 0x20000018 " in index, index)

        p, _, files = run("window", True)
        check("a directory that holds a capture is left as it is",
              p.returncode == 0 and "File exists" in p.stderr and len(files) == 2, p.stderr)
        with open(at("window", "commit-000001.cs"), "r+b") as f:
            f.truncate(40)
        d = decode(at("window"))
        check("the decode step refuses a file that was cut", d.returncode == 1, d.stdout)

        p, _, files = run("version", True, build="1190910")
        check("another galcore version: said, nothing captured, the client undisturbed",
              p.returncode == 0 and files == [] and "galcore is 6.4.11.1190910" in p.stderr, p.stderr)
        p, _, files = run("off", True, directory=False)
        check("no directory: silent and nothing captured", p.returncode == 0 and not files and not p.stderr, p.stderr)
        p, _, files = run("count", True, KEEP="3x")
        check("a KEEP that is not a count: said, nothing captured",
              p.returncode == 0 and not files and "is not a count" in p.stderr, p.stderr)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
