#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Turn the run directories of an OK3572-C dEQP tree into an ok3572 gles2 slice.

  python3 -I tools/cts/ok3572-tree-slice.py --part NAME --commit SHA40 --date YYYY-MM-DD \\
      --out SLICEDIR [--rows L1,L2,...] RECORDS_DIR [RERUN_RECORDS_DIR...]

RECORDS_DIR is what `tools/cts/ok3572-deqp-images.sh --run` wrote
(records/ok3572-c/<tree>): one run directory of `tools/board.sh ok3572-c run`
per row, <YYYYMMDD-HHMM>-<label>-<sha8>[.x], with console.txt (else
console.raw), meta.txt and console-row.txt. The reruns follow, earlier first.

The NanoPC-T6's writer (tools/cts/t6-tree-slice.py) does the work: its
best_captures() ranks the captures of each row by the merge rule of
t6-console-row.py (done, reset, hang, console-lost, noboot; then more result
lines, then the later directory, then the later name), read here through the
OK3572-C's reader (tools/cts/ok3572_tree_row.py: this board's lines, the
"HH:MM:SS " stamp of board.sh's console.txt taken off, the image's part of
the whole cycle kept); its redact() and redact_rest() redact the console
(console-redact.py, then mali-slice-redact.py's patterns for node@addr,
SerialNumber values and UUIDs). Each row's best capture is written as
SLICEDIR/<label>.console.txt with three '#' lines in front.

refusals.tsv (with refusals.tsv.license), in the form of the T6's slices
(`case refusal`, tools/cts/log/README.md), is read from those redacted
consoles by mali-refusal-family.py's reader, so its text is redacted as they
are: the info log of the case's `yakogl-refusal:` line, whitespace and the
line's `\\n`/`\\r` folded to one space, cut where the console cut it. A case
with several refusal lines keeps the last one before its `deqp: <Status>`
line, the one that made it fail: dEQP ended the case there, and it went past
the earlier ones. A refusal outside any test case (before the first `Test
case` line, or between a case's result and the next) and dEQP's probe are no
case's. No refused case: no file.

SLICEDIR must be tools/cts/log/<date>-ok3572-gles2-<part>-<sha8> (slices.py's
board name for the OK3572-C is `ok3572`; <sha8> is --commit's first eight). It
gets slice.txt (board=ok3572, set=gles2, commit, date, result=cases,
scope=rows ...) and cases.tsv (`slices.py cases`), then `slices.py check` and
`mali-slice-redact.py` run on it.

The rows file the rows came from (tools/cts/mali-gles2-tree.txt, or another
table such as tools/cts/ok3572-ms4-tree.txt) is named in the scope line:
--rows-file FILE (a tools/cts/*.txt path), else RECORDS_DIR/rows-file.txt
(written by `ok3572-deqp-images.sh --run`), else tools/cts/mali-gles2-tree.txt.
Records naming two files together: exit 2.

--rows names the rows the part must cover (default: the rows found in the
records). A row with no usable capture (none, noboot, or a best capture with
no result line) is named on stderr and the exit code is 1; its file is not
written, so its cases are not in cases.tsv and `slices.py state --mustpass`
shows them as Unnamed. No Lost status is invented.

Exit 0: slice written and checked. 1: a row unusable, or the checks failed.
2: usage error or an unreadable directory.
Which image ran: each RECORDS_DIR's image-variant.txt (written by
`ok3572-deqp-images.sh --run` from the images' .config): variant=oldwalks is
the image built with MALI_SHADER_NIR=0 (old-walks.conf,
CONFIG_YAKOGL_MALI_SHADER_NIR=n: the old walks alone). The slice then gets
variant=oldwalks, its scope says so, and SLICEDIR must be named
...-ok3572-gles2-<part>-<sha8>-oldwalks (the default image's name is
unchanged), so `slices.py state --board ok3572 --set gles2 --variant oldwalks`
selects it and the default state does not. The variant word is taken as the
record says it: records written while the shader NIR path was opt-in say
variant=snir for its image and still give ...-snir slices with variant=snir. A
directory without the file (records from before the switch) or with variant=
is the default image of its commit (the shader NIR path since it became the
default, issue #11251; the old walks before). Records of two variants given
together: exit 2.
Which EGL config: each RECORDS_DIR's image-gl-config.txt (written by
`ok3572-deqp-images.sh --run` from the images' .config):
CONFIG_DEQP_GL_CONFIG_NAME="rgba8888d24s8ms4" is the 4x multisample image
(DEQP_MS4=1), and the scope line says so; ="" or no file (records from before
it was written) is a single-sampled image. Records of both kinds given
together: exit 2.
Self-test: tools/cts/ok3572-tree-selftest.sh.
"""
import argparse
import importlib.util
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))


def load(name, file):
    spec = importlib.util.spec_from_file_location(name, os.path.join(HERE, file))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


T6 = load("t6_tree_slice", "t6-tree-slice.py")
ROW = load("ok3572_tree_row", "ok3572_tree_row.py").row
REFUSAL = load("mali_refusal_family", "mali-refusal-family.py")


def die(msg, rc=2):
    print("ok3572-tree-slice: " + msg, file=sys.stderr)
    sys.exit(rc)


MS4_CONFIG = "rgba8888d24s8ms4"
MS4_SCOPE = ", 4x multisample EGL config %s (DEQP_MS4=1, CONFIG_DEQP_GL_CONFIG_NAME)" % MS4_CONFIG


def image_gl_config(d):
    """CONFIG_DEQP_GL_CONFIG_NAME of d/image-gl-config.txt ('' for a
    single-sampled image or no file)"""
    try:
        with open(os.path.join(d, "image-gl-config.txt"), encoding="utf-8") as f:
            lines = [l.strip() for l in f if l.strip() and not l.startswith("#")]
    except FileNotFoundError:
        return ""
    except OSError as e:
        die("%s/image-gl-config.txt: %s" % (d, e.strerror))
    m = re.fullmatch(r'CONFIG_DEQP_GL_CONFIG_NAME="(%s|)"' % MS4_CONFIG, "\n".join(lines))
    if not m:
        die('%s/image-gl-config.txt: want one line CONFIG_DEQP_GL_CONFIG_NAME="%s" or =""' % (d, MS4_CONFIG))
    return m.group(1)


def refusal_text(line, _table):
    """The info log of a `yakogl-refusal: compile|link ...: <log>` line, on one
    line; '' when the line was cut before it."""
    m = re.match(r"yakogl-refusal: (?:compile|link)\b.*?: ", line)
    return re.sub(r"(?:\\[nr]|\s)+", " ", line[m.end():]).strip() if m else ""


def write_refusals(out, labels):
    """out/refusals.tsv and its licence from the slice's consoles; with no
    refused case neither file is left."""
    refused = {}
    for label in labels:
        per, _ = REFUSAL.read_console(os.path.join(out, label + ".console.txt"), {}, refusal_text)
        for case, texts in per.items():
            texts = [t for t in texts if t]
            if texts:
                refused[case] = texts[-1]
    tsv = os.path.join(out, "refusals.tsv")
    if not refused:
        for p in (tsv, tsv + ".license"):
            if os.path.exists(p):
                os.remove(p)
        return
    with open(tsv, "w", encoding="utf-8") as f:
        f.write("case\trefusal\n" + "".join("%s\t%s\n" % kv for kv in sorted(refused.items())))
    with open(tsv + ".license", "w", encoding="utf-8") as f:
        f.write("\n".join([l[2:] for l in T6.LICENCE]
                          + ["Results of our OK3572-C dEQP-GLES2 run, written by tools/cts/ok3572-tree-slice.py."]) + "\n")


def main(argv):
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    ap.add_argument("--part", required=True)
    ap.add_argument("--commit", required=True)
    ap.add_argument("--date", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--rows", help="comma-separated labels the part must cover")
    ap.add_argument("--rows-file", help="the table the rows came from, tools/cts/<name>.txt")
    ap.add_argument("records", nargs="+")
    a = ap.parse_args(argv)
    if not re.fullmatch(r"[0-9a-f]{40}", a.commit):
        die("--commit needs the full 40-hex sha")
    if not re.fullmatch(r"\d{4}-\d{2}-\d{2}", a.date):
        die("--date needs YYYY-MM-DD")
    if not re.fullmatch(r"[A-Za-z0-9]+", a.part):
        die("--part is one word")
    variants = {d: T6.image_variant(d) for d in a.records}
    if len(set(variants.values())) > 1:
        die("the records are of different images (image-variant.txt): %s; one slice holds one variant"
            % ", ".join("%s variant=%s" % (d, v) for d, v in variants.items()))
    variant = next(iter(variants.values()))
    configs = {d: image_gl_config(d) for d in a.records}
    if len(set(configs.values())) > 1:
        die("the records are of different EGL configs (image-gl-config.txt): %s; one slice holds one config"
            % ", ".join("%s %s" % (d, c or "single-sampled") for d, c in configs.items()))
    ms4 = next(iter(configs.values()))
    rf = {}
    for d in a.records:
        try:
            lines = [l.strip() for l in open(os.path.join(d, "rows-file.txt"), encoding="utf-8") if l.strip() and not l.startswith("#")]
        except FileNotFoundError:
            continue
        except OSError as e:
            die("%s/rows-file.txt: %s" % (d, e.strerror))
        if len(lines) != 1:
            die("%s/rows-file.txt: want one line, the table's path" % d)
        rf[d] = lines[0]
    if a.rows_file:
        rows_file = a.rows_file
    elif len(set(rf.values())) > 1:
        die("the records ran rows files of different names (rows-file.txt): %s" % ", ".join("%s: %s" % kv for kv in rf.items()))
    else:
        rows_file = next(iter(rf.values()), "tools/cts/mali-gles2-tree.txt")
    if not re.fullmatch(r"tools/cts/[A-Za-z0-9_.-]+\.txt", rows_file):
        die("the rows file must be tools/cts/<name>.txt, not %s" % rows_file)
    name = os.path.basename(os.path.normpath(a.out))
    want = "%s-ok3572-gles2-%s-%s" % (a.date, a.part, a.commit[:8]) + ("-" + variant if variant else "")
    if name != want:
        die("--out must be a directory named %s (tools/cts/log/README.md), not %s" % (want, name))
    for d in a.records:
        if not os.path.isdir(d) or not os.access(d, os.R_OK | os.X_OK):
            die("%s: not a readable directory" % d)

    caps = T6.best_captures(ROW, a.records)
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
        title = "# %s: console of the OK3572-C dEQP image, capture %s (%s), redacted" % (label, os.path.basename(rd), verdict)
        with open(os.path.join(a.out, label + ".console.txt"), "w", encoding="utf-8") as f:
            f.write("\n".join(T6.LICENCE + [title]) + "\n" + T6.redact_rest(T6.redact(body)))
        taken.append(label)
        print("ok3572-tree-slice: %s <- %s (%s, %d results)" % (label, os.path.basename(rd), verdict, n))
    for label, why in unusable:
        print("ok3572-tree-slice: %s: no usable capture: %s" % (label, why), file=sys.stderr)
    if not taken:
        print("ok3572-tree-slice: no row has a usable capture: no slice written", file=sys.stderr)
        return 1
    write_refusals(a.out, taken)

    with open(os.path.join(a.out, "slice.txt"), "w", encoding="utf-8") as f:
        f.write("\n".join(T6.LICENCE + [
            "# %s: what ran, against which commit, when (tools/cts/log/README.md, \"The slice format\")" % name,
            "board=ok3572", "set=gles2", "commit=" + a.commit, "date=" + a.date, "result=cases"]
            + (["variant=" + variant] if variant else []) + [
            "scope=rows %s of %s, Zephyr images (U-Boot's go, tools/board.sh ok3572-c)%s%s"
            % (" ".join(taken), rows_file, MS4_SCOPE if ms4 else "", T6.VARIANT_SCOPE.get(variant, ""))]) + "\n")

    slices = os.path.join(HERE, "slices.py")
    rc = subprocess.run([sys.executable, "-I", slices, "cases", a.out]).returncode
    if rc == 0:
        rc = subprocess.run([sys.executable, "-I", slices, "check", a.out]).returncode
    if rc == 0:
        rc = subprocess.run([sys.executable, "-I", os.path.join(HERE, "mali-slice-redact.py"), a.out]).returncode
    if rc != 0:
        print("ok3572-tree-slice: the slice failed its checks", file=sys.stderr)
        return 1
    return 1 if unusable else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
