#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# mali-refusal-family.py: each case of an OK3572 gles2 slice with the MaliError
# family of its refusal, on a made-up slice (banner, probes, a cut message, a
# link refusal, a result line split by the watchdog line).
# gate-row: row: tools   mali-refusal-family selftest (refusal family per case, probes apart)
# gate-row: run: python3 -I tools/cts/testdata/mali-refusal-family/selftest.py
"""Selftest of mali-refusal-family.py on a small made-up slice (no board data).

    python3 -I tools/cts/testdata/mali-refusal-family/selftest.py
"""
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
TOOL = os.path.join(os.path.dirname(os.path.dirname(HERE)), "mali-refusal-family.py")
P = "dEQP-GLES2.functional.a."
WANT = {
    P + "first": ("Pass", ""),            # banner and the 243-byte probe name no case
    P + "ctrl": ("NotSupported", "ControlFlow"),   # the v_color link line is a probe
    P + "cut": ("Fail", "LoopMediump"),   # message cut by the console
    P + "offs": ("NotSupported", "link-offsets"),
    P + "bare": ("Fail", "-"),
    P + "split": ("Pass", ""),            # rejoined across the watchdog line
}
r = subprocess.run([sys.executable, "-I", TOOL, os.path.join(HERE, "slice")], capture_output=True, text=True)
fails = []
if r.returncode:
    fails.append("exit %d: %s" % (r.returncode, r.stderr))
got, probes = {}, []
for ln in r.stdout.splitlines():
    f = ln.split("\t")
    if f[0] == "# probe":
        probes.append(f[1:])
    else:
        got[f[0]] = tuple(f[1:])
if got != WANT:
    fails.append("cases: want %r got %r" % (WANT, got))
kinds = sorted((p[1], p[2], p[3]) for p in probes)
if kinds != [("compile", "probe", "Arithmetic"), ("compile", "probe", "LoopVertex"),
             ("link", "ES2ContextInfo", "v_color")]:
    fails.append("probes: %r" % kinds)
for f in fails:
    print("FAIL:", f)
sys.exit(1 if fails else 0)
