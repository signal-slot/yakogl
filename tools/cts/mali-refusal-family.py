#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Print each case of an OK3572/T6 gles2 slice with the MaliError family of
its refusal.

    python3 -I tools/cts/mali-refusal-family.py <slice dir>

Reads <slice>/cases.tsv and the slice's console files (*.console.txt, or
console/*.log); a slice without console files (the redacted shader NIR
slices) is read from <slice>/refusals.tsv instead.  One tab-separated line per case: case, status, family.  The
family is empty for a Pass; for a not-pass case it is the MaliError variant(s)
whose message() text (src/shaderc/online/mali_codegen.rs, read at run time)
the refusal printed before the result carries, "link-offsets" for the link's
varying-offset refusal, "other" for any other refusal text, "-" for none.

Console forms handled:
  - 'yakogl-refusal: form=1' is a banner, not a refusal.
  - a compile refusal before a row's first test case, or the 243-byte
    fragment refusal in its first case block, is dEQP's probe: attributed to
    no case, printed after the cases as '# probe' lines.
  - a 'v_color' glLinkProgram line is the ES2ContextInfo probe, also '# probe'.
  - a result line split by an interleaved 'yakogl-wdt:' line is rejoined.
"""
import glob
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
CODEGEN = os.path.join(HERE, "..", "..", "src", "shaderc", "online", "mali_codegen.rs")
WDT = re.compile(r"yakogl-wdt: [^\n]*? ms$")


def messages(path=CODEGEN):
    """{variant: message text} from the message() table."""
    src = open(path, encoding="utf-8").read()
    start = src.index("pub const fn message(self)")
    body = src[start:]
    out = {}
    for m in re.finditer(r'MaliError::(\w+)\s*=>\s*(?:\{\s*)?"((?:[^"\\]|\\.)*)"', body):
        out.setdefault(m.group(1), m.group(2).replace('\\"', '"').replace("\\\\", "\\"))
    return out


def rejoin(lines):
    out = []
    i = 0
    while i < len(lines):
        ln = lines[i]
        m = WDT.search(ln)
        if m and m.start() > 0 and i + 1 < len(lines):
            out.append(ln[:m.start()] + lines[i + 1])
            i += 2
        else:
            out.append(ln)
            i += 1
    return out


def family(text, table):
    """The console cuts a long message, so match the text after 'Mali(' as a
    prefix of a message() text (or a whole one); a cut that fits several
    variants names them all, joined with '|'."""
    i = text.find("Mali(")
    if i >= 0:
        t = text[i + 5:]
        if t.endswith(")"):
            t = t[:-1]
        hits = [n for n, msg in table.items() if t and msg.startswith(t)]
        if hits:
            return "|".join(hits)
    if "varying at different offsets" in text:
        return "link-offsets"
    return "other"


def read_console(path, table, take=family):
    """-> ({case: [family...]}, [(form, family) probes]); take(line, table)
    gives what is kept of a refusal line in the family's place
    (ok3572-tree-slice.py keeps its text)."""
    lines = rejoin(open(path, encoding="utf-8", errors="replace").read().splitlines())
    per, probes = {}, []
    pending, started, first = [], False, True
    for ln in lines:
        if ln.startswith("Test case '"):
            if not started:
                probes += [("compile", "probe", f) for _, f in pending]
            # a refusal between two cases belongs to neither
            pending = []
            started = True
        elif ln.startswith("yakogl-refusal:"):
            if ln.startswith("yakogl-refusal: form="):
                continue
            m = re.match(r"yakogl-refusal: (compile|link)\b.*?(?:bytes=(\d+))?: ", ln)
            fam = take(ln, table)
            if not started or (first and m and m.group(2) == "243" and "stage=fragment" in ln):
                probes.append(("compile", "probe", fam))
            else:
                pending.append(("refusal", fam))
        elif "glLinkProgram" in ln and "v_color" in ln:
            probes.append(("link", "ES2ContextInfo", "v_color"))
        else:
            m = re.match(r"deqp: (\w+) (dEQP-\S+)$", ln)
            if m:
                per[m.group(2)] = [f for _, f in pending]
                pending, first = [], False
    return per, probes


def main(argv):
    if len(argv) != 2:
        sys.exit("usage: mali-refusal-family.py <slice dir>")
    d = argv[1]
    table = messages()
    cases = [ln.rstrip("\n").split("\t") for ln in open(os.path.join(d, "cases.tsv"), encoding="utf-8")
             if not ln.startswith("#") and ln.strip()]
    if not cases or cases[0][0] != "case":
        sys.exit("cases.tsv: no header")
    per, probes = {}, []
    files = sorted(glob.glob(os.path.join(d, "*.console.txt")) + glob.glob(os.path.join(d, "console", "*.log")))
    for f in files:
        p, pr = read_console(f, table)
        per.update(p)
        probes += [(os.path.basename(f),) + x for x in pr]
    rtsv = os.path.join(d, "refusals.tsv")
    if not files and os.path.exists(rtsv):
        # A redacted slice keeps no console text, only refusals.tsv: one
        # line per case with the library's message (case, refusal).
        for ln in open(rtsv, encoding="utf-8"):
            f = ln.rstrip("\n").split("\t", 1)
            if len(f) == 2 and f[0].startswith("dEQP-"):
                per.setdefault(f[0], []).append(family(f[1], table))
    for c in cases[1:]:
        status = c[1]
        fam = ""
        if status != "Pass":
            fam = ",".join(dict.fromkeys(per.get(c[0], []))) or "-"
        print("%s\t%s\t%s" % (c[0], status, fam))
    for f, kind, form, fam in probes:
        print("# probe\t%s\t%s\t%s\t%s" % (f, kind, form, fam))


if __name__ == "__main__":
    main(sys.argv)
