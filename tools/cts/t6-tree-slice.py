#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Turn the console records of a NanoPC-T6 Zephyr dEQP tree into a t6-gles2 slice.

  python3 -I tools/cts/t6-tree-slice.py --part NAME --commit SHA40 --date YYYY-MM-DD \\
      --out SLICEDIR [--rows L1,L2,...] RECORDS_DIR [RERUN_RECORDS_DIR...]

RECORDS_DIR is what `t6-deqp-images.sh --run` wrote (records/nanopc-t6/<tree>):
one run directory <YYYYMMDD-HHMM>-<label>-<sha8>[.x] per row, each with
console.txt (else uart.log) and console-row.txt. The reruns follow, earlier
first. Per row the capture the merge rule of `t6-console-row.py --merge` ranks
best is taken (done, reset, hang, console-lost, noboot; within a status more
result lines, then the later directory, then the later name) and written,
redacted (console-redact.py, then the patterns of mali-slice-redact.py for
node@addr, SerialNumber values and UUIDs, then mali-slice-redact.py checks the slice), as
SLICEDIR/<label>.console.txt with three '#' lines in front.

SLICEDIR must be tools/cts/log/<date>-t6-gles2-<part>-<sha8>[-<variant>]. It
gets slice.txt (board=t6, set=gles2, commit, date, result=cases, [variant=,]
scope=rows ...) and cases.tsv (`slices.py cases`), then `slices.py check`
runs on it.

Which image ran: each RECORDS_DIR's image-variant.txt (written by
`t6-deqp-images.sh --run` from the image's .config): variant=oldwalks is the
image built with MALI_SHADER_NIR=0 (old-walks.conf,
CONFIG_YAKOGL_MALI_SHADER_NIR=n: the old walks alone); the slice then gets
variant=oldwalks and its scope says so. The variant word is taken as the
record says it: records written while the shader NIR path was opt-in say
variant=snir for its image (CONFIG_YAKOGL_MALI_SHADER_NIR=y) and still give
variant=snir slices. A directory without the file (records from before the
switch) or with variant= is the default image of its commit (the shader NIR
path since it became the default, issue #11251; the old walks before). Records
of two variants given together: exit 2 (no slice mixes them).

--rows names the rows the part must cover (default: the rows found in the
records). A row with no usable capture (none, noboot, or a best capture with no
result line) is named on stderr and the exit code is 1; its file is not
written, so its cases are not in cases.tsv and `slices.py state --mustpass`
shows them as Unnamed. No Lost status is invented.

The image's console carries `deqp: <Status> <case>` lines only: no `Test case`
/ `  <Status> (<message>)` line (CONFIG_DEQP_ECHO_QPA is off), so every detail
in cases.tsv is empty ('-' in the sense of "no message kept").

Exit 0: slice written and checked. 1: a row unusable, or the checks failed.
2: usage error or an unreadable directory.
Self-test: tools/cts/t6-tree-slice-selftest.sh.
"""
import argparse
import importlib.util
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
LICENCE = ["# SPDX-License-Identifier: Apache-2.0",
           "# SPDX-FileCopyrightText: 2026 Signal Slot, Inc."]


def load(name, file):
    spec = importlib.util.spec_from_file_location(name, os.path.join(HERE, file))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def die(msg, rc=2):
    print("t6-tree-slice: " + msg, file=sys.stderr)
    sys.exit(rc)


def best_captures(row_mod, dirs):
    """{label: ranked captures, best first}; the rank is merge()'s"""
    caps = {}
    for di, d in enumerate(dirs):
        try:
            names = sorted(os.listdir(d))
        except OSError as e:
            die("%s: %s" % (d, e.strerror))
        for name in names:
            m = row_mod.RE_RUNDIR.match(name)
            rd = os.path.join(d, name)
            if not m or not os.path.isdir(rd):
                continue
            r = row_mod.read_capture(rd)
            if r is None:
                continue
            verdict, text = r
            cases = row_mod.case_lines(text)
            rank = row_mod.ORDER.index(verdict) if verdict in row_mod.ORDER else len(row_mod.ORDER)
            caps.setdefault(m.group(1), []).append(
                (rank, -len(cases), -di, row_mod._inv(name), verdict, rd, text, len(cases)))
    return {k: sorted(v) for k, v in caps.items()}


def redact(text):
    r = subprocess.run([sys.executable, "-I", os.path.join(HERE, "console-redact.py"), "-"],
                       input=text.encode("utf-8"), capture_output=True)
    if r.returncode != 0:
        die("console-redact.py failed: " + r.stderr.decode("utf-8", "replace").strip())
    return r.stdout.decode("utf-8", "replace")


_RULES = {}


def rules():
    """The two rule modules, loaded once: mali-slice-redact.py (the slice check's
    patterns) and console-redact.py (its UUID pattern). No second rule list."""
    if not _RULES:
        _RULES["mali"] = load("mali_slice_redact", "mali-slice-redact.py")
        _RULES["console"] = load("console_redact", "console-redact.py")
    return _RULES


def redact_rest(text):
    """What console-redact.py leaves and the slice check refuses: every line the
    check's kinds() flags gets the check's own patterns replaced, so the slice
    passes it: node@addr and user@host (userhost), a SerialNumber value
    (usb-serial), a UUID anywhere (console-redact.py's UUID pattern)."""
    mali, con = rules()["mali"], rules()["console"]
    uuid = re.compile(con.UUID.pattern.decode("ascii"))
    out = []
    for line in text.split("\n"):
        line = uuid.sub("<uuid>", line)
        ks = mali.kinds(line)
        if "usb-serial" in ks:
            # any value after ':' or '=' (even a placeholder) is a hit: drop the sign too
            line = re.sub(r"(SerialNumber)[:=]\s*\S+", r"\1 <redacted>", line, flags=re.I)
        if "userhost" in ks:
            line = mali.USERHOST.sub("<userhost>", line)
        out.append(line)
    return "\n".join(out)


# what the scope line adds for a variant of the Mali compile path: snir is
# the historical opt-in shader NIR image, oldwalks the opt-in old walks' one
VARIANT_SCOPE = {
    "snir": ", CONFIG_YAKOGL_MALI_SHADER_NIR=y",
    "oldwalks": ", CONFIG_YAKOGL_MALI_SHADER_NIR=n (the old walks alone)",
}


def image_variant(d):
    """variant= of d/image-variant.txt ('' for the default image or no file)"""
    try:
        lines = open(os.path.join(d, "image-variant.txt"), encoding="utf-8").read().splitlines()
    except FileNotFoundError:
        return ""
    except OSError as e:
        die("%s/image-variant.txt: %s" % (d, e.strerror))
    vs = [l[len("variant="):].strip() for l in lines if l.startswith("variant=")]
    if len(vs) != 1 or (vs[0] and not re.fullmatch(r"[A-Za-z0-9]+", vs[0])):
        die("%s/image-variant.txt: want one line variant=<word or nothing>" % d)
    return vs[0]


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--part", required=True)
    ap.add_argument("--commit", required=True)
    ap.add_argument("--date", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--rows", help="comma-separated labels the part must cover")
    ap.add_argument("records", nargs="+")
    a = ap.parse_args(argv)
    if not re.fullmatch(r"[0-9a-f]{40}", a.commit):
        die("--commit needs the full 40-hex sha")
    if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", a.date):
        die("--date needs YYYY-MM-DD")
    if not re.fullmatch(r"[A-Za-z0-9]+", a.part):
        die("--part is one word")

    variants = {d: image_variant(d) for d in a.records}
    if len(set(variants.values())) > 1:
        die("the records are of different images (image-variant.txt): %s; one slice holds one variant"
            % ", ".join("%s variant=%s" % (d, v) for d, v in variants.items()))
    variant = next(iter(variants.values()))

    row_mod = load("t6_console_row", "t6-console-row.py")
    caps = best_captures(row_mod, a.records)
    labels = [l for l in a.rows.split(",") if l] if a.rows else sorted(caps)
    if not labels:
        die("no run directory found under " + " ".join(a.records))

    os.makedirs(a.out, exist_ok=True)
    taken, unusable = [], []
    for label in labels:
        cl = caps.get(label)
        if not cl:
            unusable.append((label, "no capture"))
            continue
        _, _, _, _, verdict, rd, text, n = cl[0]
        if n == 0:
            unusable.append((label, "best capture is %s with no result line (%s)" % (verdict, os.path.basename(rd))))
            continue
        body = text.replace("\x00", "").replace("\r", "")
        title = "# %s: console of the T6 dEQP image, capture %s (%s), redacted" % (label, os.path.basename(rd), verdict)
        with open(os.path.join(a.out, label + ".console.txt"), "w", encoding="utf-8") as f:
            f.write("\n".join(LICENCE + [title]) + "\n" + redact_rest(redact(body)))
        taken.append(label)
        print("t6-tree-slice: %s <- %s (%s, %d results)" % (label, os.path.basename(rd), verdict, n))
    for label, why in unusable:
        print("t6-tree-slice: %s: no usable capture: %s" % (label, why), file=sys.stderr)
    if not taken:
        print("t6-tree-slice: no row has a usable capture: no slice written", file=sys.stderr)
        return 1

    name = os.path.basename(os.path.normpath(a.out))
    with open(os.path.join(a.out, "slice.txt"), "w", encoding="utf-8") as f:
        f.write("\n".join(LICENCE + [
            "# %s: what ran, against which commit, when (tools/cts/log/README.md, \"The slice format\")" % name,
            "board=t6", "set=gles2", "commit=" + a.commit, "date=" + a.date, "result=cases"]
            + (["variant=" + variant] if variant else []) + [
            "scope=rows %s of the T6 gles2 tree, Zephyr images (kexec)%s" % (
                " ".join(taken), VARIANT_SCOPE.get(variant, ""))]) + "\n")
    if variant and not name.endswith("-" + variant):
        print("t6-tree-slice: note: variant=%s; such a slice is named ...-<sha8>-%s" % (variant, variant), file=sys.stderr)

    slices = os.path.join(HERE, "slices.py")
    rc = subprocess.run([sys.executable, "-I", slices, "cases", a.out]).returncode
    if rc == 0:
        rc = subprocess.run([sys.executable, "-I", slices, "check", a.out]).returncode
    if rc == 0:
        rc = subprocess.run([sys.executable, "-I", os.path.join(HERE, "mali-slice-redact.py"), a.out]).returncode
    if rc != 0:
        print("t6-tree-slice: the slice failed its checks", file=sys.stderr)
        return 1
    return 1 if unusable else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
