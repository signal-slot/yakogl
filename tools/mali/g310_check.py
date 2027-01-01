#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Check the committed deqp_*.expect.json references on the G310v2 and G610.

    tools/mali/g310_check.sh [--since REV] [--build-dir DIR] [--scratch DIR] [REF...]
    tools/mali/g310_check.sh --probe [--build-dir DIR]

REF is a glob or a name (deqp_arith_x, deqp_arith_x.expect.json or a path);
default tools/mali/testdata/deqp_*.expect.json. --since REV keeps the
references whose files (.expect.json, .vert, .frag) were added or changed
since REV (git diff REV, plus untracked files).

For each reference: the pair <name>.vert/.frag is drawn on the Mesa shim with
--gpu g610 under the first option set whose `pan_ref_diff.py extract --draw`
(with --attributes where the committed file has attributes) equals the
committed file (the trace name aside); the same set is drawn with --gpu
g310v2 and the two extracts are compared with `pan_ref_diff.py diff-ref`.
A reference whose "trace" names a `.pan_shc.json` (a vertex shader past the
FAU, which the shim cannot draw: deqp_ref.sh --instrument pan_shc) is
reproduced through pan_shc instead: glsl2pan.py with the G610's id and with
the G310v2's (0xac740001, variant 1), compared the same way. pan_shc is
$PAN_SHC, else pan_shc of the dependency MESA_PAN_TREE (tools/cts/deps.toml;
without the variable, $CONNECTED_DEPS_DIR/mesa-pan/mesa-26.2.1), and needs
glslangValidator ($GLSLANG, else on PATH).
One line per reference: IDENTICAL, DIFFERS <fields>, NO-OPTION-SET (no
pair, or no option set reproduces the committed reference: skipped) or ERROR
(a tool failed, so nothing was compared: the command and its message follow).
Summary: "N identical, M differ, K skipped" (ERROR references are in none of
the three and are counted on a line of their own); exit 1 if any differ or
any is an ERROR.

A tool that ended with an error is not a skip. The one exception is a shim
draw that gl_ref.py itself refused under one option set: the link or compile
failed ("gl_ref: link failed: ..."), or the draw ran to its end with GL
rejecting a call (glGetError 0x500..0x502, e.g. more than 16 attributes in
declaration order). The next option set is tried; when every set is refused,
nothing was drawn and that is an ERROR too. pan_shc has no such refusal: its
option sets (--prim, --gpu-id) apply to every program, so any exit but 0 is
an ERROR.

The shim: <build dir>/inst, the build dir being --build-dir, else the
dependency MESA_SHIM_WORK (tools/cts/deps.toml), else
$CONNECTED_DEPS_DIR/mesa-shim.

Nothing is built here: the G310 rows run at the same time as each other and as
other rows that read these trees, and both build scripts start by deleting
theirs. A missing one is made before the run with
`tools/cts/deps-env.sh --build MESA_SHIM_WORK` (or MESA_PAN_TREE). --probe
draws nothing: it exits 0 when the shim, pan_shc and glslangValidator are all
there, else names what is missing and exits 1 (the rows' gap-unless).
"""
import glob
import json
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
DATA = os.path.join(HERE, "testdata")
# first match wins, the order of the sweep in docs/notes/mali-g310-vs-g610.md
OPTION_SETS = [
    ["--uniform-values"],
    [],
    ["--prim", "points", "--uniform-values"],
    ["--prim", "points"],
    # struct-member samplers (intvalvs tex_*): gl_ref.py --struct-samplers
    ["--uniform-values", "--struct-samplers"],
    ["--struct-samplers"],
]
FIELDS = ("words", "fau", "work_reg_count", "preload", "va")
STATUSES = ("IDENTICAL", "DIFFERS", "NO-OPTION-SET", "ERROR")
# gl_ref.py's own refusals of a program under one option set (the module text)
REFUSED_STDERR = re.compile(r"^gl_ref: (?:link failed: .*|.* does not compile: .*)$", re.M)
REFUSED_STDOUT = re.compile(r"^gl_ref: attributes .*, glGetError 0x50[012]$", re.M)
MESSAGE_LINES = 12


class ToolError(Exception):
    """A tool could not run or ended with an error: nothing was compared."""

    def __init__(self, cmd, returncode, message):
        lines = (message or "").strip().split("\n")[-MESSAGE_LINES:]
        end = "" if returncode is None else " (exit %d)" % returncode
        super().__init__("\n".join(["command: %s%s" % (shlex.join(cmd), end)]
                                   + ["  " + x for x in lines if x]))


class Refused(str):
    """draw()'s answer for a refused program: why, as a ToolError's text."""


def strip(ref):
    """A reference without the field that names its trace file."""
    return {k: v for k, v in ref.items() if k != "trace"}


def bind_option_sets(ref):
    """Option sets for a reference with a `.bind` file (glBindAttribLocation
    lines `name location`); [] when it has none."""
    path = ref[:-len(".expect.json")] + ".bind"
    if not os.path.isfile(path):
        return []
    pairs = []
    for line in open(path):
        line = line.split("#")[0].split()
        if len(line) == 2:
            pairs.append("%s=%s" % tuple(line))
    if not pairs:
        return []
    b = ",".join(pairs)
    return [["--uniform-values", "--attrib-bindings", b], ["--attrib-bindings", b]]


def pick_option_set(extract_for, committed, extra=()):
    """The first option set whose extract equals the committed reference.

    extract_for(opts) returns the extract (dict) or None when the draw was
    refused (a failed tool raises ToolError instead). Returns the option list,
    or None when no set matches.
    """
    want = strip(committed)
    for opts in OPTION_SETS + list(extra):
        got = extract_for(opts)
        if got is not None and strip(got) == want:
            return opts
    return None


def diff_fields(a, b):
    """Names of the fields in which two extracts differ ([] when identical)."""
    out = []
    ra, rb = a.get("regions", {}), b.get("regions", {})
    for name in sorted(set(ra) | set(rb)):
        if name not in ra or name not in rb:
            out.append("%s(region)" % name)
            continue
        for f in FIELDS:
            if ra[name].get(f) != rb[name].get(f):
                out.append("%s.%s" % (name, f))
    for key in sorted((set(a) | set(b)) - {"regions", "trace"}):
        if a.get(key) != b.get(key):
            out.append(key)
    return out


DIFFREF = re.compile(r"pan_ref_diff: (\d+) region\(s\) compared, (\d+) differ or missing")


def parse_diffref(text):
    """(regions compared, differing) from diff-ref's last summary line, or None."""
    m = None
    for m in DIFFREF.finditer(text):
        pass
    return (int(m.group(1)), int(m.group(2))) if m else None


SUMMARY = re.compile(r"^(\d+) identical, (\d+) differ, (\d+) skipped$", re.M)


def parse_summary(text):
    """(identical, differ, skipped) from a run's summary line, or None."""
    m = SUMMARY.search(text)
    return tuple(int(x) for x in m.groups()) if m else None


def format_summary(results):
    """results: {name: (status, detail)} -> the summary line."""
    def n(s):
        return sum(1 for v in results.values() if v[0] == s)
    return "%d identical, %d differ, %d skipped" % (n("IDENTICAL"), n("DIFFERS"), n("NO-OPTION-SET"))


def format_line(name, status, detail):
    sep = "\n" if status == "ERROR" else " "
    return "%s %s" % (status, name) + ("" if status == "IDENTICAL" or not detail else sep + detail)


def select(args, since=None, changed=()):
    """Reference paths for the command line: globs or names, then --since."""
    found = set()
    for p in args or [os.path.join(DATA, "deqp_*.expect.json")]:
        for c in (p, os.path.join(DATA, p), os.path.join(DATA, p + ".expect.json")):
            found.update(glob.glob(c))
    found = {f for f in found if f.endswith(".expect.json")}
    if since is not None:
        keep = {os.path.abspath(os.path.join(ROOT, c)) for c in changed}
        found = {f for f in found if os.path.abspath(f) in keep}
    return sorted(found)


def git_changed(rev):
    def git(*a):
        return subprocess.run(["git", "-C", ROOT] + list(a), check=True,
                              capture_output=True, text=True).stdout.split("\n")
    names = git("diff", "--name-only", "--diff-filter=AMR", rev, "--", "tools/mali/testdata")
    names += git("ls-files", "--others", "--exclude-standard", "tools/mali/testdata")
    # a changed shader changes its reference's draw, so .vert/.frag count too
    return sorted({re.sub(r"\.(expect\.json|vert|frag)$", ".expect.json", n)
                   for n in names if n.endswith((".expect.json", ".vert", ".frag"))})


def shim_work(build_dir):
    """The shim's work directory, or None when nothing names one."""
    work = build_dir or os.environ.get("MESA_SHIM_WORK")
    if not work and os.environ.get("CONNECTED_DEPS_DIR"):
        work = os.path.join(os.environ["CONNECTED_DEPS_DIR"], "mesa-shim")
    return os.path.abspath(work) if work else None


def have_shim(work):
    inst = os.path.join(work, "inst")
    dirs = [os.path.join(inst, "lib64")]
    if os.path.isdir(os.path.join(inst, "lib")):
        dirs += [os.path.join(inst, "lib", x) for x in os.listdir(os.path.join(inst, "lib"))]
    return any(os.path.isfile(os.path.join(d, "libpanfrost_noop_drm_shim.so")) for d in dirs)


def shim_missing(work):
    """Why there is no shim to draw on, or None when there is one."""
    if work and have_shim(work):
        return None
    return ("no drm-shim build%s (MESA_SHIM_WORK: tools/cts/deps-env.sh --build MESA_SHIM_WORK)"
            % (" in " + work if work else ""))


def pair_of(ref):
    base = ref[:-len(".expect.json")]
    v, f = base + ".vert", base + ".frag"
    return (v, f) if os.path.isfile(v) and os.path.isfile(f) else None


def read_text(path):
    try:
        with open(path, errors="replace") as f:
            return f.read()
    except FileNotFoundError:
        return ""


def draw(work, vs, fs, out, gpu, opts):
    """Draw once: the trace path, or Refused when gl_ref.py refused the
    program under these options. Any other failure raises ToolError."""
    cmd = ["bash", os.path.join(HERE, "drm_shim_ref.sh"), "run", work, vs, fs, out, "--gpu", gpu] + opts
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode == 0:
        return out + ".trace"
    # drm_shim_ref.sh passes on only the end of the draw's stderr
    err = read_text(out + ".stderr")
    said = REFUSED_STDERR.search(err) or REFUSED_STDOUT.search(read_text(out + ".stdout"))
    if said:
        return Refused(str(ToolError(cmd, r.returncode, said.group(0))))
    raise ToolError(cmd, r.returncode, "\n".join([err.strip(), r.stderr.strip()]))


def extract(trace, attributes):
    cmd = [sys.executable, "-I", os.path.join(HERE, "pan_ref_diff.py"), "extract", trace, "--draw"]
    if attributes:
        cmd.append("--attributes")
    r = subprocess.run(cmd, capture_output=True, text=True)
    if r.returncode != 0:
        raise ToolError(cmd, r.returncode, r.stderr)
    try:
        return json.loads(r.stdout)
    except ValueError as e:
        raise ToolError(cmd, r.returncode, "its output is not JSON: %s" % e)


PAN_SHC_GPUS = {"g610": [], "g310v2": ["--gpu-id", "ac740001", "--gpu-variant", "1"]}
PAN_SHC_PRIMS = ("triangles", "points")


def pan_shc_binary():
    """Path of pan_shc: $PAN_SHC, else the MESA_PAN_TREE dependency's; None
    when nothing names one."""
    if os.environ.get("PAN_SHC"):
        return os.environ["PAN_SHC"]
    tree = os.environ.get("MESA_PAN_TREE")
    if not tree and os.environ.get("CONNECTED_DEPS_DIR"):
        tree = os.path.join(os.environ["CONNECTED_DEPS_DIR"], "mesa-pan", "mesa-26.2.1")
    return os.path.join(tree, "build-pan/src/panfrost/pan_shc/pan_shc") if tree else None


def pan_shc_missing(binary):
    """Why there is no pan_shc to run, or None when there is one."""
    if binary and os.access(binary, os.X_OK):
        return None
    return ("no pan_shc%s (MESA_PAN_TREE: tools/cts/deps-env.sh --build MESA_PAN_TREE)"
            % (" at " + binary if binary else ""))


def glslang_missing():
    """Why glsl2pan.py has no glslangValidator to run, or None."""
    name = os.environ.get("GLSLANG", "glslangValidator")
    if shutil.which(name):
        return None
    return "no %s (glslangValidator: install glslang, or set GLSLANG)" % (name or "GLSLANG")


def pan_shc_extract(binary, pair, gpu, prim, tmp):
    """The extract of one pan_shc run (what deqp_ref.sh writes). A failed run
    raises ToolError."""
    sys.path.insert(0, HERE)
    import pan_ref_diff
    out = os.path.join(tmp, "%s.%s.json" % (gpu, prim))
    env = dict(os.environ, PAN_SHC=binary)
    cmd = [sys.executable, "-I", os.path.join(HERE, "glsl2pan.py"), pair[0], pair[1],
           "--prim", prim] + PAN_SHC_GPUS[gpu]
    shown = ["env", "PAN_SHC=" + binary] + cmd
    with open(out, "w") as f:
        r = subprocess.run(cmd, stdout=f, stderr=subprocess.PIPE, text=True, errors="replace",
                           env=env)
    if r.returncode != 0:
        raise ToolError(shown, r.returncode, r.stderr)
    try:
        _, regions, _, sec = pan_ref_diff.read_pan_shc(out)
    except (SystemExit, ValueError, KeyError, TypeError) as e:
        raise ToolError(shown, r.returncode, "cannot read its output: %r" % e)
    return {"secondary_offset": sec, "regions": {
        name: {"va": r["va"], "found": True, "words": ["%016x" % w for w in r["words"]],
               "text": [], "work_reg_count": r["work_reg_count"],
               "preload": "0x%016x" % r["preload"],
               "fau": [None if w is None else "%08x" % w for w in r["fau"]]}
        for name, r in regions.items()}}


def check_pan_shc(pair, committed, tmp):
    """(status, detail) for a reference that came from pan_shc."""
    binary = pan_shc_binary()
    missing = pan_shc_missing(binary) or glslang_missing()
    if missing:
        sys.exit("g310_check: " + missing)
    want = strip(committed)
    for prim in PAN_SHC_PRIMS:
        a = pan_shc_extract(binary, pair, "g610", prim, tmp)
        if strip(a) != want:
            continue
        b = pan_shc_extract(binary, pair, "g310v2", prim, tmp)
        fields = diff_fields(a, b)
        if not fields:
            return "IDENTICAL", "pan_shc --prim " + prim
        return "DIFFERS", " ".join(fields)
    return "NO-OPTION-SET", "pan_shc does not reproduce the G610 reference"


def check_one(work, ref, tmp):
    """(status, detail) for one reference."""
    pair = pair_of(ref)
    if pair is None:
        return "NO-OPTION-SET", "no .vert/.frag pair"
    with open(ref) as f:
        committed = json.load(f)
    if committed.get("trace", "").endswith(".pan_shc.json"):
        return check_pan_shc(pair, committed, tmp)
    attrs = "attributes" in committed
    count = [0]
    drawn, refused = [], []

    def extract_for(opts, gpu="g610"):
        count[0] += 1
        t = draw(work, pair[0], pair[1], os.path.join(tmp, "d%d" % count[0]), gpu, opts)
        if isinstance(t, Refused):
            refused.append(t)
            return None
        drawn.append(t)
        return extract(t, attrs)

    opts = pick_option_set(extract_for, committed, bind_option_sets(ref))
    if opts is None:
        if not drawn:
            return "ERROR", "every option set was refused, the first by\n" + refused[0]
        return "NO-OPTION-SET", "no option set reproduces the G610 reference"
    a = extract_for(opts)
    b = extract_for(opts, "g310v2")
    if a is None:
        return "ERROR", "a second G610 draw of the matching set was refused\n" + refused[-1]
    if b is None:
        return "DIFFERS", "g310v2 draw failed"
    fa, fb = os.path.join(tmp, "a.json"), os.path.join(tmp, "b.json")
    for path, ex in ((fa, a), (fb, b)):
        with open(path, "w") as f:
            json.dump(ex, f)
    cmd = [sys.executable, "-I", os.path.join(HERE, "pan_ref_diff.py"), "diff-ref", fa, fb]
    r = subprocess.run(cmd, capture_output=True, text=True)
    parsed = parse_diffref(r.stdout)
    if not parsed:
        raise ToolError(cmd, r.returncode, r.stderr or r.stdout)
    fields = diff_fields(a, b)
    if r.returncode == 0 and parsed[1] == 0 and not fields:
        return "IDENTICAL", " ".join(opts)
    return "DIFFERS", " ".join(fields) or "diff-ref"


def parse_args(argv):
    """(since, build_dir, keep, refs) or None for a usage error."""
    vals = {"--since": None, "--build-dir": None, "--scratch": None}
    args = []
    i = 0
    while i < len(argv):
        if argv[i] in vals:
            if i + 1 >= len(argv):
                return None
            vals[argv[i]] = argv[i + 1]
            i += 2
        else:
            args.append(argv[i])
            i += 1
    return vals["--since"], vals["--build-dir"], vals["--scratch"], args


def main(argv):
    if "-h" in argv or "--help" in argv:
        print(__doc__)
        return 0
    probe = "--probe" in argv
    argv = [a for a in argv if a != "--probe"]
    parsed = parse_args(argv)
    if parsed is None:
        print(__doc__, file=sys.stderr)
        return 2
    since, build_dir, keep, args = parsed
    work = shim_work(build_dir)
    if probe:
        missing = [m for m in (shim_missing(work), pan_shc_missing(pan_shc_binary()),
                               glslang_missing()) if m]
        if missing:
            print("g310_check: " + "; ".join(missing))
        return 1 if missing else 0
    refs = select(args, since, git_changed(since) if since else ())
    if not refs:
        print("g310_check: no reference selected")
        print(format_summary({}))
        return 0
    missing = shim_missing(work)
    if missing:
        sys.exit("g310_check: " + missing)
    results = {}
    for ref in refs:
        name = os.path.basename(ref)[:-len(".expect.json")]
        with tempfile.TemporaryDirectory(prefix="g310_check.", dir=keep) as tmp:
            try:
                results[name] = check_one(work, ref, tmp)
            except ToolError as e:
                results[name] = ("ERROR", str(e))
            except (OSError, ValueError, subprocess.SubprocessError) as e:
                results[name] = ("ERROR", "%s: %s" % (type(e).__name__, e))
        print(format_line(name, *results[name]), flush=True)
    print(format_summary(results))
    errors = sum(1 for v in results.values() if v[0] == "ERROR")
    if errors:
        print("g310_check: %d reference(s) not compared: a tool failed (the ERROR lines)" % errors)
    return 1 if errors or any(v[0] == "DIFFERS" for v in results.values()) else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
