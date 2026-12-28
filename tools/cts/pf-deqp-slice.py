#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The record slice of a pf_deqp run (dEQP-GLES2 or -GLES3, Orange Pi Zero 2W,
tools/mali/panfrost/README.md, "pf_deqp").

  BOARD_HOST=<board> tools/cts/pf-deqp-slice.py fetch --out RAW [--dir /root/deqp] [--name full]
  tools/cts/pf-deqp-slice.py slice RAW [--name full] [--out SLICEDIR] [--session S]
                                   [--suffix W] [--date YYYY-MM-DD] [--build STR]
                                   [--not-on-main]

fetch copies <name>.tsv, <name>.tsv.d/, <name>.tsv.run and <name>.out of the
board's --dir, the board's dmesg (dmesg.txt) and writes fetch.txt: the
laptop's clock at the fetch. RAW is raw output: keep it under build/ or
records/ (gitignored). BOARD_HOST comes from the environment alone; SSH
names another ssh.

slice writes the slice directory (default
tools/cts/log/<date>-zero2w-<module>-[<session>-]<sha8>[-<suffix>]) in the form
of the Mali runner's (tools/cts/mali-deqp-run.sh; tools/cts/log/README.md):
slice.txt, cases.tsv (slices.py cases), results.tsv (case status detail;
Fault and JobTimeout are kept, slices.py reads them as Crash and Timeout),
refusals.tsv, meta.txt, chunks.tsv (one row a dEQP child of pf_deqp), kmsg/
(the kernel lines between a child's markers), README.md
(mali-slice-readme.py) and the .license sidecars.

The module (gles2 or gles3) is the one the results' case names start with, and
pf_deqp's own module= line (<name>.tsv.run) must agree; a slice is one module.

The date is the laptop's clock at the fetch (fetch.txt), or --date for a raw
directory fetched by hand. The board has no RTC and its clock can be weeks
off, and a file's time says when it was copied: neither is read.

The commit is read from pf_deqp's build string (<name>.tsv.run, else
<name>.out; --build must agree). A "-dirty" build, a commit git does not
know, a commit not on origin/main (MAIN_REF; --not-on-main to try the tool
on a work branch's run) and a --mock run are refused.

Every file is redacted (tools/cts/slice_redact.py: addresses, MACs, serials,
home paths, BOARD_HOST, this host's and user's names, the private values of
YAKOGL_REDACTION_PRIVATE[_FILE]), then checked by mali-slice-redact.py and
slices.py check; a slice that fails either is not written. Exit 0: written.
1: refused (the message says why). 2: usage.
"""
import argparse
import importlib.util
import io
import os
import re
import shlex
import shutil
import socket
import subprocess
import sys
import tarfile
import tempfile
import datetime
import getpass

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))
BOARD = "zero2w"                     # slice.txt's board and the directory name
META_BOARD = "orangepi-zero2w"       # meta.txt's board= (mali-deqp-tally.py)
# pf_deqp's modules: the cases' first word, and what the library was built with
# (tools/mali/panfrost/deqp-build.sh; pf_deqp.rs refuses the other library).
MODULES = {"gles2": ("dEQP-GLES2", "features=report-es2"),
           "gles3": ("dEQP-GLES3", "features=none")}
LABEL = "Orange Pi Zero 2W"
# pf_deqp.rs's HEADER; later columns may be appended to it.
COLUMNS = ("case", "status", "detail", "draws_refused", "shaders_refused",
           "work_lost", "job_faults", "refusal", "seconds")
STATUSES = ("Pass", "Fail", "NotSupported", "QualityWarning", "CompatibilityWarning",
            "ResourceError", "InternalError", "Crash", "Timeout",
            "Fault", "JobTimeout", "Lost")
LICENSE = ("SPDX-License-Identifier: Apache-2.0\n"
           "SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n"
           "Results of our " + LABEL + " %s run, written by tools/cts/pf-deqp-slice.py.\n")
SPDX = ("# SPDX-License-Identifier: Apache-2.0\n"
        "# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n")


class Refused(Exception):
    pass


def module(fname):
    spec = importlib.util.spec_from_file_location(fname.replace("-", "_").replace(".py", ""),
                                                  os.path.join(HERE, fname))
    mod = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(mod)
    return mod


def read(path):
    """the file's text, or None when there is none"""
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            return f.read()
    except FileNotFoundError:
        return None
    except OSError as e:
        raise Refused("%s: %s" % (path, e.strerror))


def one_line(s):
    return re.sub(r"\s+", " ", s).strip()


# ------------------------------------------------------------------- fetch

def fetch(a):
    host = os.environ.get("BOARD_HOST")
    if not host:
        raise Refused("BOARD_HOST is not set (the board's lease gives it)")
    ssh = shlex.split(os.environ.get("SSH", "ssh"))
    n = a.name
    if not re.fullmatch(r"[A-Za-z0-9_.-]+", n):
        raise Refused("--name %r: a plain file name stem" % n)
    if os.path.exists(a.out) and os.listdir(a.out):
        raise Refused("%s is not empty: a fetch takes a new directory" % a.out)

    def run(cmd, what):
        r = subprocess.run(ssh + [host, cmd], capture_output=True)
        if r.returncode != 0:
            # not the command line: it holds the host
            raise Refused("%s failed on the board (ssh exit %d)" % (what, r.returncode))
        return r.stdout

    files = ["%s.tsv" % n, "%s.tsv.d" % n, "%s.tsv.run" % n, "%s.out" % n]
    q = shlex.quote
    tar = run("cd %s && test -f %s && tar czf - $(ls -d %s 2>/dev/null)"
              % (q(a.dir), q(files[0]), " ".join(map(q, files))), "copying the results")
    dmesg = run("dmesg", "dmesg")
    hostname = run("hostname", "hostname").decode(errors="replace").strip()
    now = datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
    os.makedirs(a.out, exist_ok=True)
    with tarfile.open(fileobj=io.BytesIO(tar), mode="r:gz") as t:
        t.extractall(a.out, filter="data")
    with open(os.path.join(a.out, "dmesg.txt"), "wb") as f:
        f.write(dmesg)
    with open(os.path.join(a.out, "fetch.txt"), "w", encoding="utf-8") as f:
        f.write("fetched=%s\n" % now)
        if hostname:
            f.write("redact=%s\n" % hostname)
    print("fetched into %s" % a.out)


# ------------------------------------------------------------------- input

def read_results(path):
    """{case: {column: value}} in the order of each case's last line"""
    text = read(path)
    if text is None:
        raise Refused("%s: no results file" % path)
    lines = text.split("\n")
    if lines[-1] == "":
        lines.pop()
    if not lines or tuple(lines[0].split("\t")[:len(COLUMNS)]) != COLUMNS:
        raise Refused("%s: line 1 is not pf_deqp's header (%s)" % (path, " ".join(COLUMNS)))
    out = {}
    for n, line in enumerate(lines[1:], 2):
        f = line.split("\t")
        if line == "\t".join(COLUMNS) or line.startswith("#"):
            continue
        if len(f) < len(COLUMNS) or not f[0]:
            raise Refused("%s:%d: not a result line (%d fields)" % (path, n, len(f)))
        r = dict(zip(COLUMNS, f))
        if r["status"] not in STATUSES:
            raise Refused("%s:%d: status %r is not one of %s" % (path, n, r["status"], ", ".join(STATUSES)))
        try:
            r["seconds"] = float(r["seconds"])
        except ValueError:
            raise Refused("%s:%d: seconds %r is not a number" % (path, n, r["seconds"]))
        out.pop(r["case"], None)
        out[r["case"]] = r
    if not out:
        raise Refused("%s: no case" % path)
    return out


def module_of(rows, rec):
    """The module of MODULES every case is of; the run's module= lines, which
    a run from before pf_deqp had modules lacks, must name it."""
    of = {t: m for m, (t, _) in MODULES.items()}
    found = {c.split(".", 1)[0] for c in rows}
    if len(found) != 1 or not found <= set(of):
        raise Refused("the cases are of %s: a slice is of one of %s"
                      % (", ".join(sorted(found)), ", ".join(sorted(of))))
    mod = of[found.pop()]
    said = set(rec.get("module", [])) - {mod}
    if said:
        raise Refused("the cases are %s's, but the run says module=%s" % (MODULES[mod][0], ", ".join(sorted(said))))
    return mod


def run_record(raw, name):
    """{key: [values in order]} of pf_deqp's <results>.run, {} without one"""
    out = {}
    for line in (read(os.path.join(raw, name + ".tsv.run")) or "").splitlines():
        if "=" in line:
            k, v = line.split("=", 1)
            out.setdefault(k, []).append(v)
    return out


def child_logs(raw, name):
    """{N: text} of <name>.tsv.d/p<N>.log"""
    d = os.path.join(raw, name + ".tsv.d")
    out = {}
    if os.path.isdir(d):
        for f in os.listdir(d):
            m = re.fullmatch(r"p(\d+)\.log", f)
            if m:
                out[int(m.group(1))] = read(os.path.join(d, f)) or ""
    return out


def attribute(rows, stdout, logs):
    """({case: child number}, {child: its first case})"""
    of, first, cur = {}, {}, None
    for line in stdout.splitlines():
        m = re.match(r"pf_deqp: child p(\d+): \d+ case\(s\) from (\S+)$", line)
        if m:
            cur = int(m.group(1))
            first[cur] = m.group(2)
            continue
        m = re.match(r"pf_deqp: (\S+) (\S+) ", line)
        if m and cur is not None and m.group(1) in rows and m.group(2) == rows[m.group(1)]["status"]:
            of[m.group(1)] = cur
    for n in sorted(logs):
        for m in re.finditer(r"^pf_deqp: case-start (\S+)$", logs[n], re.M):
            if m.group(1) in rows:
                of[m.group(1)] = n
    if not of:
        raise Refused("no case can be given to a dEQP child: neither the stdout file nor "
                      "the .tsv.d/ logs are this run's")
    return of, first


def chunks_of(rows, of):
    """[(child number, [case])]: the results split where the child changes; a
    case no child began (not-run, board-lost) stays with the case before it"""
    out = []
    lead = next(of[c] for c in rows if c in of)
    cur = lead
    for case in rows:
        cur = of.get(case, cur)
        if not out or out[-1][0] != cur:
            out.append((cur, []))
        out[-1][1].append(case)
    return out


def between_markers(dmesg, n, first):
    """the kernel lines of child p<n>, or None without both markers. The last
    start marker with the child's first case counts: an earlier run on the
    same boot has its own p<n>. Without that case's name (the child is not in
    the stdout file), the last start marker of p<n>."""
    si = None
    for i, line in enumerate(dmesg):
        m = re.search(r"yakogl-run-start pf_deqp p%d (\S+)$" % n, line)
        if m and first in (None, m.group(1)):
            si = i
    if si is None:
        return None
    for i in range(si + 1, len(dmesg)):
        if dmesg[i].endswith("yakogl-run-end pf_deqp p%d" % n):
            return [l for l in dmesg[si + 1:i] if l.strip()]
    return None


def identity(rec, logs, dmesg):
    """(gpu, driver, kernel) as pf_deqp or dmesg report them, 'unknown' else"""
    gpu = driver = kernel = None
    lines = rec.get("gpu", [])
    if not lines:
        for n in sorted(logs):
            m = re.search(r"^yakogl-mali-panfrost: \S+ (\S+ [\d.]+, gpu_id .*)$", logs[n], re.M)
            if m:
                lines = [m.group(1)]
                break
    if lines:
        m = re.match(r"(.*?), (gpu_id .*)$", lines[-1])
        if m:
            driver, gpu = m.group(1), m.group(2)
    if rec.get("kernel"):
        kernel = rec["kernel"][-1]
    text = "\n".join(dmesg)
    if not gpu:
        m = re.search(r"panfrost \S+: (mali-\S+ id 0x[0-9a-f]+ .*)$", text, re.M)
        if m:
            gpu = m.group(1)
    if not driver:
        m = re.search(r"Initialized (panfrost [\d.]+) ", text)
        if m:
            driver = m.group(1)
    if not kernel:
        m = re.search(r"Linux version (\S+)", text)
        if m:
            kernel = m.group(1)
    return tuple(one_line(x or "unknown") for x in (gpu, driver, kernel))


def git(*args):
    r = subprocess.run(["git", "-C", HERE] + list(args), capture_output=True, text=True)
    return r.returncode, r.stdout.strip()


def build_commit(a, rec, stdout):
    found = rec.get("build") or re.findall(r"^pf_deqp: build (\S+)$", stdout, re.M)
    if len(set(found)) > 1:
        raise Refused("the run has two builds (%s): one slice is one build" % ", ".join(sorted(set(found))))
    build = found[0] if found else a.build
    if not build:
        raise Refused("no 'pf_deqp: build' line in the run; --build gives the string")
    if a.build and a.build != build:
        raise Refused("--build %s, but the run says %s" % (a.build, build))
    if build.endswith("-dirty") or build == "unknown":
        raise Refused("build %s is not a commit" % build)
    m = re.search(r"-g([0-9a-f]{7,40})$", build) or re.fullmatch(r"([0-9a-f]{7,40})", build)
    if not m:
        raise Refused("build %r is not a git describe string" % build)
    rc, commit = git("rev-parse", "--verify", "--quiet", m.group(1) + "^{commit}")
    if rc != 0:
        raise Refused("build %s: git knows no commit %s (fetch it)" % (build, m.group(1)))
    ref = os.environ.get("MAIN_REF", "origin/main")
    on_main = git("merge-base", "--is-ancestor", commit, ref)[0] == 0
    if not on_main and not a.not_on_main:
        raise Refused("commit %s is not on %s: board images are built from main "
                      "(--not-on-main only tries the tool)" % (commit[:8], ref))
    return build, commit, on_main


# ------------------------------------------------------------------- slice

def make(a):
    raw, name = a.raw, a.name
    if not os.path.isdir(raw):
        raise Refused("%s: not a directory" % raw)
    rows = read_results(os.path.join(raw, name + ".tsv"))
    stdout = read(os.path.join(raw, name + ".out"))
    if stdout is None:
        raise Refused("%s: no stdout file" % os.path.join(raw, name + ".out"))
    rec = run_record(raw, name)
    if rec.get("mock") or re.search(r"on the G31 mock OSAL", stdout):
        raise Refused("a --mock run is not a board result")
    mod = module_of(rows, rec)
    title_of, features = MODULES[mod]
    tree = "tools/cts/%s-mustpass.txt" % mod
    logs = child_logs(raw, name)
    fetched = dict(l.split("=", 1) for l in (read(os.path.join(raw, "fetch.txt")) or "").splitlines()
                   if l.startswith("fetched=")).get("fetched", "")
    date = a.date or fetched[:10]
    if not date:
        raise Refused("no fetch.txt (the fetch subcommand writes it): --date gives the run day by the laptop's clock")
    try:
        datetime.date.fromisoformat(date)
    except ValueError:
        raise Refused("date %r is not YYYY-MM-DD" % date)
    for what, v in (("--session", a.session), ("--suffix", a.suffix)):
        if v and not re.fullmatch(r"[A-Za-z0-9]+(-[A-Za-z0-9]+)*", v):
            raise Refused("%s %r: letters, digits and '-'" % (what, v))
    build, commit, on_main = build_commit(a, rec, stdout)

    dtext = read(os.path.join(raw, "dmesg.txt"))
    dmesg = [l.rstrip() for l in dtext.splitlines()] if dtext is not None else []
    if dtext is None:
        print("pf-deqp-slice: note: no dmesg.txt: the slice has no kernel lines", file=sys.stderr)
    of, first = attribute(rows, stdout, logs)
    gpu, driver, kernel = identity(rec, logs, dmesg)
    for what, v in (("GPU id", gpu), ("driver", driver), ("kernel", kernel)):
        if v == "unknown":
            print("pf-deqp-slice: note: the run does not report the %s" % what, file=sys.stderr)
    rc, cts = git("show", "%s:tools/cts/mali-deqp-build.sh" % commit)
    m = re.search(r"^CTS_COMMIT=([0-9a-f]{40})$", cts, re.M)
    if rc != 0 or not m:
        raise Refused("no CTS_COMMIT in tools/cts/mali-deqp-build.sh of %s" % commit[:8])
    cts = m.group(1)

    words = []
    host = os.environ.get("BOARD_HOST", "")
    if host:
        words += [host, host.rsplit("@", 1)[-1]] + ([host.split("@", 1)[0]] if "@" in host else [])
    words += [socket.gethostname(), getpass.getuser()] + os.environ.get("REDACT_EXTRA", "").split()
    words += [l.split("=", 1)[1] for l in (read(os.path.join(raw, "fetch.txt")) or "").splitlines()
              if l.startswith("redact=")]
    os.environ["REDACT_WORDS"] = "\n".join(words)
    red = module("slice_redact.py").redactor()

    sha8 = commit[:8]
    stem = "-".join(filter(None, [date, BOARD, mod, a.session, sha8, a.suffix]))
    out = a.out or os.path.join(HERE, "log", stem)
    if os.path.exists(out):
        raise Refused("%s exists: a slice is never edited" % out)

    tmp = tempfile.mkdtemp(prefix="pf-deqp-slice.")
    try:
        d = os.path.join(tmp, os.path.basename(os.path.normpath(out)))
        os.makedirs(os.path.join(d, "kmsg"))
        files = []

        def put(rel, text):
            with open(os.path.join(d, rel), "w", encoding="utf-8") as f:
                f.write(text)
            files.append(rel)

        # a Lost case's detail is the reason word alone, as the Mali runner
        # writes it (mali-rerun-tree.py reads it whole)
        def detail(r):
            d = one_line(r["detail"])
            return d.split(":", 1)[0] if r["status"] == "Lost" else red(d)

        put("results.tsv", "case\tstatus\tdetail\n" + "".join(
            "%s\t%s\t%s\n" % (red(c), r["status"], detail(r)) for c, r in rows.items()))
        put("refusals.tsv", "case\trefusal\n" + "".join(
            "%s\t%s\n" % (red(c), red(one_line(r["refusal"]))) for c, r in rows.items()
            if r["refusal"] not in ("-", "") and r["status"] != "Lost"))

        table = ["row\tlabel\tcases\tstatus\tseconds\tkmsg\tresets\tssh_after\tboot_same\texit_line"]
        for i, (n, cases) in enumerate(chunks_of(rows, of), 1):
            lab = "p%d" % n
            lines = between_markers(dmesg, n, first.get(n))
            nk = resets = "-"
            bad = False
            if lines is not None:
                pf = [l for l in lines if "panfrost" in l]
                nk = str(len(lines))
                resets = str(sum(1 for l in pf if re.search(r"sched timeout|reset", l, re.I)))
                bad = resets != "0" or any(re.search(r"fault", l, re.I) for l in pf)
                if lines:
                    put("kmsg/%s.txt" % lab, "".join(red(l) + "\n" for l in lines))
            why = [rows[c]["detail"] for c in cases if rows[c]["status"] == "Lost"]
            status = next((s for s, p in (("lost", "board-lost"), ("hang", "chunk-hang"), ("crash", "chunk-crash"))
                           if any(w.startswith(p) for w in why)), None)
            if status is None:
                bad = bad or any(rows[c]["status"] in ("Fault", "JobTimeout") for c in cases)
                status = "fault" if bad else "done"
            table.append("\t".join([str(i), lab, str(len(cases)), status,
                                    str(round(sum(rows[c]["seconds"] for c in cases))),
                                    nk, resets, "-", "-", "-"]))
        put("chunks.tsv", "\n".join(table) + "\n")

        boots = rec.get("boot_id") or ["unknown"]
        meta = [("commit", commit), ("session", a.session or "adhoc"), ("rows", "1-%d" % (len(table) - 1)),
                ("tree", tree), ("boot_id_before", boots[0]), ("boot_id_after", boots[-1]),
                ("kernel", kernel), ("lib", "pf_deqp %s,%s" % (build, features)),
                # the board's clock is not the record's
                ("started", "unknown"), ("ended", "unknown"),
                ("board", META_BOARD), ("gpu", gpu), ("driver", driver), ("cts", cts),
                ("fetched", fetched or "unknown")]
        put("meta.txt", "".join("%s=%s\n" % (k, red(v)) for k, v in meta))

        for rel in files:
            with open(os.path.join(d, rel + ".license"), "w", encoding="utf-8") as f:
                f.write(LICENSE % title_of)

        title = os.path.basename(d)
        scope = ("pf_deqp on the board (%s, Mali-G31 over panfrost): %d cases of %s%s"
                 % (LABEL, len(rows), tree, "" if on_main else "; the commit was not on main when sliced"))
        keys = [("board", BOARD), ("set", mod), ("commit", commit), ("date", date),
                ("result", "cases"), ("scope", scope)]
        with open(os.path.join(d, "slice.txt"), "w", encoding="utf-8") as f:
            f.write(SPDX + '# %s: what ran, against which commit, when (tools/cts/log/README.md, "The slice format")\n'
                    % title + "".join("%s=%s\n" % kv for kv in keys))

        def tool(script, *args, what):
            r = subprocess.run([sys.executable, "-I", os.path.join(HERE, script)] + list(args),
                               capture_output=True, text=True)
            if r.returncode != 0:
                raise Refused("%s: %s" % (what, (r.stdout + r.stderr).strip()))

        tool("slices.py", "cases", d, what="slices.py cases")
        tool("mali-slice-readme.py", "--write", d, what="mali-slice-readme.py")
        tool("slices.py", "check", d, what="slices.py check")
        user = ["--user", host.split("@", 1)[0]] if "@" in host and not host.startswith("root@") else []
        tool("mali-slice-redact.py", *user, d, what="redaction check")
        if not os.listdir(os.path.join(d, "kmsg")):
            os.rmdir(os.path.join(d, "kmsg"))
        os.makedirs(os.path.dirname(os.path.abspath(out)), exist_ok=True)
        shutil.copytree(d, out)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    print("wrote %s (%d cases)" % (out, len(rows)))


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = ap.add_subparsers(dest="cmd", required=True)
    p = sub.add_parser("fetch")
    p.add_argument("--out", required=True)
    p.add_argument("--dir", default="/root/deqp")
    p.add_argument("--name", default="full")
    p = sub.add_parser("slice")
    p.add_argument("raw")
    p.add_argument("--name", default="full")
    for o in ("--out", "--session", "--suffix", "--date", "--build"):
        p.add_argument(o)
    p.add_argument("--not-on-main", action="store_true")
    a = ap.parse_args()
    try:
        fetch(a) if a.cmd == "fetch" else make(a)
    except Refused as e:
        print("pf-deqp-slice: %s" % e, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
