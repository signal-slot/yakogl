#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
#
# Runs the capture library on the host against a fake galcore (fake_galcore.c)
# and clients that commit known words (commits.c) and draw with known programs
# (programs.c), then the decode step on what was captured. Needs a C compiler (CC, default cc); no board, no driver.
#
# gate-row: row: host    vivante galcore-capture: copies a fake commit's words and programs, changes nothing, decodes them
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
# What a program prints: etna-dis's line for an instruction it knows.
ETNA_DIS = '''#!/bin/sh
[ "$1 $2" = "etna-dis --hex" ] || exit 2
case $3 in *0x11110004*) echo "instruction 0: unknown" >&2; exit 1 ;; esac
printf -- '--hex: 1 instructions\\n000 [%s] nop   t1, void\\n' "$3"
'''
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


def decode(directory, *args, tool=None):
    env = {k: v for k, v in os.environ.items() if k != "YAKOGL_TOOLS"}
    if tool:
        env["YAKOGL_TOOLS"] = tool
    return subprocess.run([sys.executable, os.path.join(TOOL, "decode.py"), directory, *args],
                          capture_output=True, text=True, env=env)


def count_up(first, words):
    return struct.pack("<%dI" % words, *range(first, first + words))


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
                                   ("commits", at(HERE, "commits.c"), ["-no-pie", "-fno-pie"]),
                                   ("programs", at(HERE, "programs.c"), ["-no-pie", "-fno-pie"])):
            subprocess.run(cc + flags + ["-o", at(out), source, "-ldl", "-lpthread"], check=True)
        for name in ("galcore", "other"):
            open(at(name), "w").close()

        def run(name, capture, build="1190909", directory=True, client=("commits", at("other")), **options):
            """(process, what the device was given, the files captured)"""
            out = at(name)
            os.makedirs(out, exist_ok=True)
            env = {k: v for k, v in os.environ.items() if not k.startswith("GALCORE_CAPTURE_")}
            env.update(LD_PRELOAD=" ".join(([at("capture.so")] if capture else []) + [at("fake.so")]),
                       FAKE_LOG=at(name + ".log"), FAKE_BUILD=build)
            env.update({"GALCORE_CAPTURE_" + k: v for k, v in options.items()})
            if directory:
                env["GALCORE_CAPTURE_DIR"] = out
            p = subprocess.run([at(client[0]), at("galcore"), *client[1:]], env=env, capture_output=True, text=True)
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

        # The programs: programs.c says what each commit is for.
        client = ("programs",)
        plain, given, _ = run("plain-programs", False, client=client)
        p, got, files = run("programs-saved", True, client=client, SKIP="1", CODE="1")
        check("with programs: the calls' results and what the device is given are the same",
              plain.returncode == 0 and p.returncode == 0 and len(given) > 0 and given == got, plain.stderr + p.stderr)
        vs, ps = "vertex-0x581b6400-3", "pixel-0x581b6800-2"
        first = {vs: count_up(0x11110000, 12), ps: count_up(0x22220000, 8)}
        want = {(1, n): w for n, w in first.items()}
        want.update({(2, ps): first[ps], (4, vs): first[vs], (4, ps): first[ps]})
        want.update({(6, vs): count_up(0x33330000, 12), (6, ps): count_up(0x44440000, 8)})
        want.update({(7, ps): count_up(0x44440000, 8)})
        want.update({(10, "vertex-0x60000000-4"): count_up(0x55550000, 16),
                     (10, "pixel-0x60000030-1"): count_up(0x5555000c, 4)})
        saved = {f: read(at("programs-saved", f)) for f in files if f.endswith(".bin")}
        want = {"commit-%06d.%s.bin" % k: v for k, v in want.items()}

        def only(commit):
            prefix = "commit-%06d." % commit
            return ({k: v for k, v in saved.items() if k.startswith(prefix)} ==
                    {k: v for k, v in want.items() if k.startswith(prefix)})
        index = read(at("programs-saved", "index.txt")).decode()

        def reported(commit, stage, why):
            return any(line.startswith("error commit %d %s program" % (commit, stage)) and why in line
                       for line in index.splitlines())
        check("a program in a mapped buffer is saved unchanged, also when an earlier commit set it", only(1), files)
        unknown = [line for line in index.splitlines() if line.startswith("error commit 2 ")]
        check("a program at an unknown address is reported and not read",
              only(2) and len(unknown) == 1 and reported(2, "vertex", "no buffer was seen at that address"), index)
        check("an unmapped buffer is not used, and is again when it is mapped again",
              only(3) and only(4) and all(reported(3, s, "no CPU mapping") for s in ("vertex", "pixel")), index)
        check("a freed buffer is no longer used",
              only(5) and all(reported(5, s, "no buffer was seen") for s in ("vertex", "pixel")), index)
        check("a new buffer at a freed one's address is used", only(6), files)
        check("a program that does not fit in its buffer is not read",
              only(7) and reported(7, "vertex", "its buffer ends before it does"), index)
        check("a context that has set no program: reported",
              only(8) and all(reported(8, s, "no commit seen set") for s in ("vertex", "pixel")), index)
        check("an address has one buffer, the newest",
              only(9) and all(reported(9, s, "no CPU mapping") for s in ("vertex", "pixel")), index)
        check("memory of the process's own is used", only(10), files)
        check("after a command of unknown length no program is known",
              only(11) and only(12) and "error commit 11 programs, a piece not followed" in index and
              all(reported(12, s, "no commit seen set") for s in ("vertex", "pixel")), index)
        check("an unlocked GPU address is no longer used",
              only(13) and all(reported(13, s, "no buffer was seen") for s in ("vertex", "pixel")), index)
        check("a lock that failed gives no address",
              only(14) and all(reported(14, s, "no buffer was seen") for s in ("vertex", "pixel")), index)
        check("nothing else is left", saved == want and "scratch" not in files, files)
        check("the number of programs is reported", "%d programs saved" % len(want) in p.stderr, p.stderr)

        d = decode(at("programs-saved"), "--commit", "1")
        check("state 0x001ac is printed as unknown: by its address",
              "0x001ac 0x001ac 0x00000005" in d.stdout.splitlines(), d.stdout)
        check("the decode step prints a program's words",
              "==== commit 1 vertex program at 0x581b6400: 3 instructions ====\n"
              "  0  0x11110000 0x11110001 0x11110002 0x11110003\n" in d.stdout, d.stdout)
        check("and says that the capture is not whole", d.returncode == 1 and "commit 2 vertex" in d.stderr, d.stderr)
        with open(at("etna-dis"), "w") as f:
            f.write(ETNA_DIS)
        os.chmod(at("etna-dis"), 0o755)
        d = decode(at("programs-saved"), "--commit", "1", tool=at("etna-dis"))
        check("with YAKOGL_TOOLS it has etna-dis's text, and goes on after an instruction that has none",
              "  0  0x11110000 0x11110001 0x11110002 0x11110003  nop   t1, void\n"
              "  1  0x11110004 0x11110005 0x11110006 0x11110007  (etna-dis does not know it)\n"
              "  2  0x11110008 0x11110009 0x1111000a 0x1111000b  nop   t1, void\n" in d.stdout, d.stdout + d.stderr)

        # The block sizes each call needs: (command, the block that is cut,
        # the least it may be, the other block as in programs.c).
        short = "a call with a short interface block, none is saved from here on"
        for call, command, cut, least, other in (("allocate", 6, "out", 80, 80), ("wrap", 7, "out", 96, 96),
                                                 ("release", 8, "in", 44, 40), ("lock", 9, "in", 84, 88),
                                                 ("lock", 9, "out", 64, 88), ("unlock", 10, "in", 72, 40)):
            for size in (least, least - 1):
                sizes = (size, other) if cut == "in" else (other, size)
                p, _, _ = run("size-%s-%s-%d" % (call, cut, size), True,
                              client=("programs", *map(str, (command, *sizes))), CODE="1")
                refused = "commit 0 programs: " + short in p.stderr
                good = p.returncode == 0 and "1 commits seen" in p.stderr
                check("%s: %s of %d bytes is %s" % (call, cut, size, "taken" if size == least else "refused"),
                      good and refused == (size != least) and (refused or short not in p.stderr),
                      "exit %d\n%s" % (p.returncode, p.stderr))

        for name, options in (("unset", {}), ("zero", {"CODE": "0"})):
            p, _, files = run("code-" + name, True, client=client, SKIP="1", KEEP="2", **options)
            index = read(at("code-" + name, "index.txt")).decode()
            check("CODE %s: the commits only" % name,
                  files == ["commit-000001.cs", "commit-000002.cs", "index.txt"] and "program" not in index + p.stderr,
                  index + p.stderr)
    return 1 if failures else 0


if __name__ == "__main__":
    sys.exit(main())
