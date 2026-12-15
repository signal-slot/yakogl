#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Write a reTerminal (CM4) run of the Pi 4's V3D 4.2 work as a slice under
tools/cts/log/ (tools/cts/log/README.md, "The slice format").

  tools/cts/pi4-slice.py --set gles3|gles2 [--out DIR] SESSION_DIR
  tools/cts/pi4-slice.py --set gltest --commit SHA40 [--date YYYY-MM-DD]
                         [--suffix WORD] [--out DIR] RECORD_DIR...
  tools/cts/pi4-slice.py --set glmark2 --commit SHA40 [--date YYYY-MM-DD]
                         [--suffix WORD] [--out DIR] RECORD_DIR

gles3, gles2: SESSION_DIR is a reTerminal session directory
`<YYYY-MM-DD>-reterminal-pi4-<set>-<sha8>[-<suffix>]` (`rowsAA-BB`), as
pi4-gles3-preflight.sh --board reterminal names it: a README.md with a
`commit: <full sha>` line (pi4-session-readme.py), a `<LABEL>.console.txt`
per image and optionally its `<LABEL>.tally.txt` (pi4-session-tally.sh) and
cycles.txt. The slice is `<date>-reterminal-<set>-<sha8>[-<suffix>]`.

gltest: each RECORD_DIR is a `tools/board.sh reterminal run` record
(records/reterminal/<YYYYMMDD-HHMM>-<name>-<image sha8>/: meta.txt,
console.txt, INDEX.txt) of a gl_test image. Such a record names no full
commit, so --commit gives it; the slice is
`<date>-reterminal-gltest-<sha8>[-<suffix>]`, the date the earliest record's
day unless --date gives it. Each record's console becomes
`<name>.console.txt` and its verdict line goes into the README.

glmark2: RECORD_DIR is the GM row's run record of `board-stage.sh reterminal
common` (records/reterminal/common-<sha8>/<YYYYMMDD-HHMM>-GM-<image sha8>/),
one record. The glmark2 image's console names no yakogl commit, so --commit
gives it (the commit the stage was built at) and the tool cannot check it
against the console. The slice is `<date>-reterminal-glmark2-<sha8>[-<suffix>]`
with `GM.console.txt`, `value=ms` in slice.txt and cases.tsv, written by
`slices.py cases` from the glmark2 console (one case per scene plus the score).

The slice holds a README.md whose title line says it was measured on the
reTerminal (CM4) and which has the `commit:` line, slice.txt (board=reterminal,
set, commit, date, result=cases, listed=all, scope), the consoles and tallies
(each .txt starts with the two SPDX lines and a title, one is added where it
lacks them), and cases.tsv, written by `slices.py cases`. The tool then runs
`slices.py check` and `check-redaction.py --files` on the slice; if either
fails, or the cases are not of the set, the directory is removed and the
exit is 1.

Refused (exit 2, nothing written): a session whose name is not a reTerminal
session of the set, whose README has no `commit:` line or one whose sha8 is
not the name's, a console that names no build (`v3d_deqp: build <id>` /
`v3d_gl_test: build <id>`) or another commit, a record that is not
board=reterminal, and a slice directory that exists.
"""
import argparse
import os
import re
import shutil
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
LICENCE = ("# SPDX-License-Identifier: Apache-2.0",
           "# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.")
MD_LICENCE = ("<!-- SPDX-License-Identifier: Apache-2.0 -->",
              "<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->")
MEASURED = "measured on the reTerminal (CM4)"
BOARD_LINE = ("Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, "
              "the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.")
SESSION = re.compile(r"^(?P<date>\d{4}-\d\d-\d\d)-(?:reterminal|cm4)-pi4-(?P<set>[a-z0-9]+)-"
                     r"(?P<sha8>[0-9a-f]{8})(?:-(?P<suffix>[a-z0-9][a-z0-9-]*))?$")
RECORD = re.compile(r"^(?P<day>\d{8})-\d{4}-(?P<name>.+)-(?P<img>[0-9a-f]{8}|probe)$")
COMMIT_LINE = re.compile(r"^commit: ([0-9a-f]{40})\s*$", re.M)
BUILD = {"gles3": re.compile(r"v3d_deqp: build ([0-9a-f]{6,40})\b"),
         "gles2": re.compile(r"v3d_deqp: build ([0-9a-f]{6,40})\b"),
         "gltest": re.compile(r"v3d_gl_test:? (?:RECORD(?: end)?, )?build ([0-9a-f]{6,40})\b")}
# the glmark2 image's console names no yakogl commit: --commit is taken as given
CASE_PREFIX = {"gles3": "dEQP-GLES3.", "gles2": "dEQP-GLES2.", "gltest": "gl_test.", "glmark2": "glmark2 "}
TREE = {"gles3": "tools/cts/pi4-gles3-tree.txt", "gles2": "tools/cts/pi4-full-tree.txt"}
WORD = re.compile(r"^[a-z0-9][a-z0-9-]*$")


class Refuse(Exception):
    pass


def tree_labels(path):
    """the '# image <LABEL>:' labels of a tree file, in its order ([] if absent)"""
    try:
        text = read(path)
    except OSError:
        return []
    return re.findall(r"^#\s*image\s+([^\s:]+)\s*:", text, re.M)


def read(path):
    with open(path, encoding="utf-8", errors="replace") as f:
        return f.read().replace("\r", "").replace("\0", "")


def same_commit(build_id, sha):
    return sha.startswith(build_id) and len(build_id) >= 8


def check_builds(text, label, set_, sha):
    ids = sorted(set(BUILD[set_].findall(text)))
    if not ids:
        raise Refuse("%s names no build (no '%s' line): its commit is unknown"
                     % (label, "v3d_gl_test: build <id>" if set_ == "gltest" else "v3d_deqp: build <id>"))
    for i in ids:
        if not same_commit(i, sha):
            raise Refuse("%s names build %s, not the commit %s" % (label, i, sha[:8]))


def with_header(text, title):
    """the text with the two SPDX lines and a '# ' title on top (kept if there)"""
    lines = text.split("\n")
    if tuple(lines[:2]) == LICENCE and len(lines) > 2 and lines[2].startswith("# "):
        return text
    return "\n".join(LICENCE + ("# " + title,)) + "\n" + text


def strip_md_head(text):
    """a session README without its SPDX comments, title and commit line"""
    lines = text.split("\n")
    while lines and (lines[0].startswith("<!--") or not lines[0].strip()):
        lines.pop(0)
    if lines and lines[0].startswith("# "):
        lines.pop(0)
    body = "\n".join(l for l in lines if not COMMIT_LINE.match(l))
    return body.strip("\n")


# ----------------------------------------------------------- the two sources

def from_session(src, set_):
    """-> (name, keys, files {name: text}, readme)"""
    base = os.path.basename(os.path.normpath(src))
    m = SESSION.match(base)
    if not m:
        raise Refuse("%s: not a reTerminal session directory "
                     "<YYYY-MM-DD>-reterminal-pi4-<set>-<sha8>[-<suffix>]" % base)
    if m.group("set") != set_:
        raise Refuse("%s: a %s session, not --set %s" % (base, m.group("set"), set_))
    rp = os.path.join(src, "README.md")
    if not os.path.isfile(rp):
        raise Refuse("%s: no README.md (pi4-session-readme.py writes it)" % base)
    readme = read(rp)
    shas = sorted(set(COMMIT_LINE.findall(readme)))
    if not shas:
        raise Refuse("%s/README.md: no 'commit: <full sha>' line" % base)
    if len(shas) > 1:
        raise Refuse("%s/README.md: two commit lines (%s)" % (base, ", ".join(s[:8] for s in shas)))
    sha = shas[0]
    if sha[:8] != m.group("sha8"):
        raise Refuse("%s/README.md: commit %s is not the directory's %s" % (base, sha[:8], m.group("sha8")))
    order = tree_labels(os.path.join(HERE, "..", "..", TREE[set_]))
    labels = sorted((f[:-len(".console.txt")] for f in os.listdir(src) if f.endswith(".console.txt")),
                    key=lambda lab: (order.index(lab) if lab in order else len(order), lab))
    if not labels:
        raise Refuse("%s: no <LABEL>.console.txt" % base)
    files = {}
    for lab in labels:
        t = read(os.path.join(src, lab + ".console.txt"))
        check_builds(t, lab + ".console.txt", set_, sha)
        files[lab + ".console.txt"] = with_header(
            t, "reTerminal (CM4) dEQP-%s image %s at %s: the console of the run (README.md)"
            % (set_.upper(), lab, sha[:8]))
        tp = os.path.join(src, lab + ".tally.txt")
        if os.path.isfile(tp):
            files[lab + ".tally.txt"] = with_header(
                read(tp), "reTerminal (CM4) dEQP-%s image %s: the tally of %s.console.txt"
                % (set_.upper(), lab, lab))
    extra = sorted(f for f in os.listdir(src) if f.endswith(".tally.txt")
                   and f[:-len(".tally.txt")] not in labels)
    if extra:
        raise Refuse("%s: a tally without its console: %s" % (base, " ".join(extra)))
    cp = os.path.join(src, "cycles.txt")
    if os.path.isfile(cp):
        files["cycles.txt"] = with_header(read(cp), "reTerminal (CM4) session %s: boot cycles" % base)
    suffix = m.group("suffix")
    name = "%s-reterminal-%s-%s%s" % (m.group("date"), set_, sha[:8], "-" + suffix if suffix else "")
    scope = "%simages %s of %s" % ("%s: " % suffix if suffix else "", " ".join(labels), TREE[set_])
    keys = {"board": "reterminal", "set": set_, "commit": sha, "date": m.group("date"),
            "result": "cases", "listed": "all", "scope": scope}
    title = "%s: Pi 4 dEQP-%s %s at %s, %s" % (
        name, set_.upper(), suffix or " ".join(labels), sha[:8], MEASURED)
    body = strip_md_head(readme)
    readme_out = "\n".join(MD_LICENCE + ("# " + title, "", "commit: %s" % sha, "", BOARD_LINE, "",
                                         "The session `%s` as a slice (tools/cts/pi4-slice.py): "
                                         "`cases.tsv` is read from the consoles by "
                                         "`tools/cts/slices.py cases`. The session README follows." % base,
                                         "", body)) + "\n"
    return name, keys, files, readme_out


def meta(path):
    out = {}
    if os.path.isfile(path):
        for l in read(path).splitlines():
            if "=" in l:
                k, v = l.split("=", 1)
                out[k] = v
    return out


def from_records(srcs, sha, date, suffix, set_="gltest"):
    what = {"gltest": "gl_test", "glmark2": "glmark2-es2"}[set_]
    files, rows, days = {}, [], []
    for src in srcs:
        base = os.path.basename(os.path.normpath(src))
        m = RECORD.match(base)
        if not m or not os.path.isdir(src):
            raise Refuse("%s: not a tools/board.sh record directory <YYYYMMDD-HHMM>-<name>-<sha8>" % base)
        mt = meta(os.path.join(src, "meta.txt"))
        if mt.get("board") != "reterminal":
            raise Refuse("%s: meta.txt says board=%s, not reterminal" % (base, mt.get("board", "(none)")))
        name = mt.get("name") or m.group("name")
        if not re.match(r"^[A-Za-z0-9][A-Za-z0-9_-]*$", name):
            raise Refuse("%s: image name %r is not a file word" % (base, name))
        if name + ".console.txt" in files:
            raise Refuse("%s: a second record of image %s" % (base, name))
        cp = os.path.join(src, "console.txt")
        if not os.path.isfile(cp):
            raise Refuse("%s: no console.txt" % base)
        t = read(cp)
        if set_ in BUILD:
            check_builds(t, base + "/console.txt", set_, sha)
        files[name + ".console.txt"] = with_header(
            t, "reTerminal (CM4) %s image %s at %s: the console of the run (README.md)" % (what, name, sha[:8]))
        verdict = ""
        ip = os.path.join(src, "INDEX.txt")
        if os.path.isfile(ip):
            verdict = next((l[len("verdict: "):] for l in read(ip).splitlines() if l.startswith("verdict: ")), "")
        rows.append((name, base, mt.get("image_sha256", "-"), mt.get("image_build", "-"),
                     mt.get("board_measured", "-"), verdict or "(no INDEX.txt verdict line)"))
        d = m.group("day")
        days.append("%s-%s-%s" % (d[:4], d[4:6], d[6:]))
    date = date or min(days)
    name = "%s-reterminal-%s-%s%s" % (date, set_, sha[:8], "-" + suffix if suffix else "")
    images = " ".join(r[0] for r in rows)
    keys = {"board": "reterminal", "set": set_, "commit": sha, "date": date, "result": "cases"}
    if set_ == "gltest":
        keys.update(listed="all", scope="gl_test images %s" % images)
    else:
        keys["value"] = "ms"
    out = list(MD_LICENCE) + [
        "# %s: %s images %s at %s, %s" % (name, what, images, sha[:8], MEASURED), "",
        "commit: %s" % sha, "", BOARD_LINE, "",
        "Records of `tools/board.sh reterminal` (records/reterminal/, gitignored) "
        "made into a slice by tools/cts/pi4-slice.py: each image's console is "
        "`<name>.console.txt`; `cases.tsv` is read from them by `tools/cts/slices.py cases`.", ""]
    for name_, base, isha, ibuild, measured, verdict in rows:
        out += ["## %s" % name_, "",
                "- record: `%s`" % base,
                "- image sha256: `%s`" % isha,
                "- image build: %s" % ibuild,
                "- board_measured: %s" % measured, "",
                "```", verdict, "```", ""]
    return name, keys, files, "\n".join(out)


# ------------------------------------------------------------ the slice itself

def slice_txt(name, keys):
    order = ("board", "set", "commit", "date", "result", "value", "listed", "scope", "replaces")
    lines = list(LICENCE) + ["# %s: what ran, against which commit, when (tools/cts/log/README.md, "
                             "\"The slice format\"); %s" % (name, MEASURED)]
    lines += ["%s=%s" % (k, keys[k]) for k in order if keys.get(k)]
    return "\n".join(lines) + "\n"


def run(cmd):
    r = subprocess.run(cmd, capture_output=True, text=True)
    return r.returncode, r.stdout + r.stderr


def write(out_root, name, keys, files, readme):
    d = os.path.join(out_root, name)
    if os.path.exists(d):
        raise Refuse("%s exists: a slice is never overwritten" % d)
    os.makedirs(d)
    try:
        for fn, text in files.items():
            with open(os.path.join(d, fn), "w", encoding="utf-8") as f:
                f.write(text if text.endswith("\n") else text + "\n")
        with open(os.path.join(d, "README.md"), "w", encoding="utf-8") as f:
            f.write(readme)
        with open(os.path.join(d, "slice.txt"), "w", encoding="utf-8") as f:
            f.write(slice_txt(name, keys))
        slices = os.path.join(HERE, "slices.py")
        rc, o = run([sys.executable, "-I", slices, "cases", d])
        if rc:
            raise Failed("slices.py cases:\n" + o)
        cases = [l.split("\t", 1)[0] for l in read(os.path.join(d, "cases.tsv")).splitlines()[4:]]
        other = [c for c in cases if not c.startswith(CASE_PREFIX[keys["set"]])]
        if other:
            raise Failed("cases.tsv holds cases not of --set %s: %s" % (keys["set"], " ".join(other[:5])))
        rc, o = run([sys.executable, "-I", slices, "check", d])
        if rc:
            raise Failed("slices.py check:\n" + o)
        rc, o = run([sys.executable, "-I", os.path.join(HERE, "check-redaction.py"), "--files"]
                    + sorted(os.path.join(d, f) for f in os.listdir(d)))
        if rc:
            # name the files and classes, never the values the check masked
            raise Failed("check-redaction.py --files found a private detail "
                         "(redact the source with tools/cts/console-redact.py):\n" + o)
    except BaseException:
        shutil.rmtree(d, ignore_errors=True)
        raise
    return d


class Failed(Exception):
    pass


def check_replaces(out_root, name, keys, names):
    """the --replaces names, each an existing slice of the same board and set"""
    seen = []
    for r in names:
        if not re.match(r"^20\d\d-[01]\d", r) or "/" in r or "," in r:
            raise Refuse("--replaces %r: not a slice directory name" % r)
        if r == name:
            raise Refuse("--replaces %s: the slice itself" % r)
        path = os.path.join(out_root, r, "slice.txt")
        if not os.path.isfile(path):
            raise Refuse("--replaces %s: no such slice under %s" % (r, out_root))
        old = dict(l.split("=", 1) for l in read(path).splitlines()
                   if "=" in l and not l.startswith("#"))
        for k in ("board", "set"):
            if old.get(k) != keys[k]:
                raise Refuse("--replaces %s: %s=%s, not %s" % (r, k, old.get(k), keys[k]))
        if r not in seen:
            seen.append(r)
    return seen


def main(argv=None):
    ap = argparse.ArgumentParser(description=__doc__.split("\n\n")[0],
                                 formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--set", required=True, choices=("gles3", "gles2", "gltest", "glmark2"))
    ap.add_argument("--out", default=os.path.join(HERE, "log"),
                    help="where the slice directory is made (default tools/cts/log)")
    ap.add_argument("--commit", help="gltest, glmark2: the full sha the images were built from")
    ap.add_argument("--date", help="gltest, glmark2: the run day YYYY-MM-DD (default: the earliest record's)")
    ap.add_argument("--suffix", help="gltest, glmark2: a word that tells slices of one commit apart")
    ap.add_argument("--replaces", action="append", default=[], metavar="SLICE",
                    help="a rerun: the name of an older slice under --out (same board and set) "
                         "this one replaces; repeatable; written as replaces= in slice.txt")
    ap.add_argument("--scope", help="the scope= line of slice.txt (one line of text; "
                                    "replaces the one the tool derives)")
    ap.add_argument("src", nargs="+")
    a = ap.parse_args(argv)
    try:
        if a.set in ("gltest", "glmark2"):
            if not a.commit or not re.fullmatch(r"[0-9a-f]{40}", a.commit):
                raise Refuse("--set %s needs --commit <full 40-hex sha> (a record names no full commit)" % a.set)
            if a.date and not re.fullmatch(r"\d{4}-\d\d-\d\d", a.date):
                raise Refuse("--date: YYYY-MM-DD")
            if a.suffix and not WORD.match(a.suffix):
                raise Refuse("--suffix: lower case letters, digits and '-'")
            if a.set == "glmark2" and len(a.src) != 1:
                raise Refuse("--set glmark2 takes one GM run record")
            got = from_records(a.src, a.commit, a.date, a.suffix, a.set)
        else:
            if a.commit or a.date or a.suffix:
                raise Refuse("--commit, --date and --suffix are for --set gltest or glmark2: a session names its own")
            if len(a.src) != 1:
                raise Refuse("--set %s takes one session directory" % a.set)
            if not os.path.isdir(a.src[0]):
                raise Refuse("%s: not a directory" % a.src[0])
            got = from_session(a.src[0], a.set)
        name, keys = got[0], got[1]
        if a.scope is not None:
            if not a.scope.strip() or "\n" in a.scope or "\r" in a.scope:
                raise Refuse("--scope: one non-empty line of text")
            keys["scope"] = a.scope.strip()
        if a.replaces:
            keys["replaces"] = ",".join(check_replaces(a.out, name, keys, a.replaces))
        print(write(a.out, *got))
        return 0
    except Refuse as e:
        print("pi4-slice: refused: %s" % e, file=sys.stderr)
        return 2
    except Failed as e:
        print("pi4-slice: %s\npi4-slice: the slice was removed" % e, file=sys.stderr)
        return 1


if __name__ == "__main__":
    sys.exit(main())
