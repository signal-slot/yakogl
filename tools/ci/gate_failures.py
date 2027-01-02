#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2027 Signal Slot, Inc.
"""What failed in each failed row of a gate run, as text that may be published.

usage: python3 -I tools/ci/gate_failures.py [<gate log>] [--limit N]
       (default build/gate-ci.log; prints the text the notice would hold)

The one extractor of tools/ci/gate_notices.py (the check-run notice
`gate-failed-details`) and tools/ci/red_main_issue.py (the issue and its
comments): both call details() and render(), with a size of their own.

A failed row's line in tools/check.sh's log names the row, not the test. What
failed stands in the row's output, which report_row (tools/gate/step.sh) keeps
whole in build/check-fail/<pid>/<n>.log and names below the row (`(whole
output: ...)`); that file is in the run's artifact, which needs a login. Here
it is read, beside the log (the artifact, downloaded to build/, holds
check-fail/ next to gate-ci.log) or from the working directory, and a few
kinds of lines are taken from it:

  a test row      each failed binary as cargo_test names it (`     Running
                  <target>`, nextest's binary id) with its failed tests:
                  libtest's `test <name> ... FAILED`, nextest's result lines
                  with a status other than PASS, SLOW, SKIP and LEAK; a failed
                  binary that names no test, with cargo_test's reason
  the order row   (tools/gate/order.sh) each failed run: the target, the kind
                  of run (one thread, threads, alone), the seed, the failed
                  tests, the row whose binary it is (its feature set) and the
                  command that runs it again
  a compile error the first `error: ` line and its `-->` place, when no test
                  is named
  a warning row   the first `warning: ` line and its place, from the log (the
                  row's output is not kept for such a row: the log quotes its
                  warnings)
  a script row    the first line with the word FAIL, when nothing above is
                  found

Without the file the lines the log quotes (the matching lines and the last 40)
are read, and the row says so. Nothing else of a row's output is published:
no free text, only lines of these shapes, each cut at LINE characters.

The repository is public, so every published line goes through clean():

  - an absolute path becomes a path inside the repository. The root is the
    working directory, $GITHUB_WORKSPACE, and what the text itself shows (the
    directory before /build/check/ or /build/check-fail/ in a path). A path
    under a cargo registry keeps its crate and file, rustc's own /rustc/<hash>/
    stays, and any other absolute path keeps its last component only, after
    `<outside the repository>`;
  - every match of a class of tools/release/redaction-scan.py (home paths,
    private and local addresses, serial numbers, bridge ports, tailnet names,
    tokens, passwords, e-mail addresses, the lab's layout, and the private
    classes when the environment gives their values) becomes `[redacted]`.
    The rules are loaded from that file, not copied; when it cannot be loaded
    nothing of a row's output is published and the text says why;
  - the names of the machine the script runs on (its host name, $RUNNER_NAME,
    the user) become `[redacted]` as whole words. $GATE_FAILURES_NAMES, when
    set, replaces them (the self-test).

The names are those of the machine that cleans, so the text is cleaned once,
on the machine the gate ran on: tools/ci/gate_notices.py runs there and, with
--details-out, keeps what details() gave in a file of the run's artifact
(save()). The red-main job runs on another machine, which does not know the
gate machine's names: tools/ci/red_main_issue.py publishes that file's text
(saved()) and never cleans a row's output itself; without the file it
publishes nothing of the rows' output and says so.

A line is cut only after it was cleaned (a cut before could leave the head of
a token that its class no longer matches).

render() bounds the text: every row gets the same share of the limit (at least
FLOOR characters while the whole has room), a row's entries that do not fit
are counted (`... N more cut`), and the rows that do not fit at all are
counted in a last line; the rows that failed on warnings are the first to go. The callers' limits are GitHub's: an annotation holds
4096 characters, an issue's body or a comment 65536.
"""
import getpass
import importlib.util
import json
import os
import re
import socket
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
SCAN = os.path.join(HERE, "..", "release", "redaction-scan.py")
LINE = 300  # characters of one published line
NAMES = 200  # characters of test names one binary or run holds
FLOOR = 1000  # characters a row has while the whole text has room
READ = 64 << 20  # bytes read of one row's output

_TS = re.compile(r"^\d{4}-\d\d-\d\dT[\d:.]+Z ?")
_ANSI = re.compile(r"\x1b\[[0-9;]*[A-Za-z]")
_CTRL = re.compile(r"[\x00-\x08\x0b-\x1f\x7f]")
# report_row's lines (tools/gate/step.sh)
_FAIL = re.compile(r"^FAIL  (?P<label>.+?)(?P<warn>: \d+ warning\(s\))?(?: \[[0-9?]+s\])?$")
_GAP = re.compile(r"^gap   .+?: an input is missing")
_TIME = re.compile(r"^      time  \+")
_WHOLE = re.compile(r"^\(whole output: (?P<path>build/check-fail/(?P<pid>\d+)/\d+\.log)\)$")
_ENTRY = re.compile(r"^(ok|gap|skip)\s+\S")
_WARNLINE = re.compile(r"^warning: | +--> ")
ORDER_ROW = re.compile(r"^test\s+order runs(:|$)")
# cargo_test's lines (tools/gate/tests.sh)
_RUNNING = re.compile(r"^     Running (.+?)(?:: not run, its log from main)?$")
_TEST = re.compile(r"^test (\S+)(?: - .*?)? \.\.\. .*FAILED$")
_NEXTEST = re.compile(r"^ *([A-Z][A-Z0-9]*(?: [A-Z0-9/]+)*) +\[ *[\d.]+s\] +(?:\( *\d+/\d+\) +)?(\S+) +(\S+)\s*$")
_NEXTEST_OK = ("PASS", "SLOW", "SKIP", "LEAK", "START")
_BINARY = re.compile(r"^  FAILED binary (.+?): (.*?)(?:, log \S+)?$")
_ERROR = re.compile(r"^error(\[E\d+\])?: ")
_ERROR_NOISE = re.compile(r"^error: (could not compile|test failed, to rerun|\d+ targets? failed|aborting due to|process didn't exit)")
_PLACE = re.compile(r"^ +--> (\S+)")
_WORD_FAIL = re.compile(r"(^|[^A-Za-z0-9_])FAIL([^A-Za-z0-9_]|$)")
# order_runs' lines (tools/gate/order.sh), as order_row prints them
_ORDER_RUN = re.compile(
    r"^order  (?P<target>\S+) \(test\): FAILED (?:(?P<how>in one thread|on threads), shuffle seed (?P<seed>\d+)[^:]*"
    r"|alone in a process): (?P<alone>.*?)(?P<cmd>\(cd .*\)), log \S+$")
_ORDER_TEST = re.compile(r"^ {9}test (\S+)(?: - .*?)? \.\.\. .*FAILED$")
_ORDER_PANIC = re.compile(r"^ {9}thread '([^']+)' .*panicked at")
_ORDER_BINARY = re.compile(r"^  FAILED binary (\S+) \(test\): passed in the row's order, .*?; the row: (.*)$")

# An absolute path: a `/` that what stands before it does not make part of a
# relative path, of a URL or of clean()'s own replacement text. So it is
# found after a quote, a backtick, a bracket, `=`, `:`, `;`, `|`, `>`, a
# one-letter flag (`-I/…`, `-L/…`) and `file://` alike; only the characters
# that can end a path component (and a second `/`, as in `https://`) keep the
# `/` relative. It ends before white space, a quote, a backtick, a bracket,
# `,`, `;`, `|`, `=` and `:` (so that each path of a `:` list is one of its
# own), but keeps rustc's `:<line>:<column>`.
_ABS = re.compile(
    r"(?:(?<=file://)|(?<=(?<![\w-])-[A-Za-z])|(?<![\w.~/+@%$})\]*?-]))"
    r"(?<!<outside the repository>)(?<!<cargo registry>)"
    r"/[A-Za-z0-9_.~-][^\s'\"`()\[\]<>{},;|=:]*(?::\d+){0,2}")
_CHECK_DIR = re.compile(r"^(/.+?)/build/check(?:-fail)?/")
# cargo's layout below a target directory: the gate's (tools/gate: set/<build>/),
# a target triple, then the profile
_TARGET = re.compile(
    r"^.*?/((?:set/[^/]+/)?(?:(?:x86_64|i[3-6]86|aarch64|arm|thumb|riscv|wasm)[a-z0-9_]*(?:-[a-z0-9_.]+){1,3}/)?"
    r"(?:debug|release)/(?:deps|examples)/[^/]+)$")
# order_register's copy of a binary under YAKOGL_CHECK_PRUNE=1 (tools/gate/order.sh)
_ORDER_COPY = re.compile(r"^(?:.*/)?build/check/[^/]+/orders/[^/]+\.bin/([^/]+)$")
_REGISTRY = re.compile(r"^.*/registry/src/[^/]+/(.+)$")
_RUSTC = re.compile(r"^/rustc/[0-9a-f]{7,40}/")
WITHHELD = ("nothing of the row's output is published: the redaction rules "
            "(tools/release/redaction-scan.py) could not be loaded")


def plain(line):
    """A log line without the runner's timestamp, colours and line end."""
    return _ANSI.sub("", _TS.sub("", line, count=1)).rstrip("\r\n")


def outer_pid(lines):
    """The pid of the check.sh whose log this is, or None.

    A failed row's report ends in `(whole output: build/check-fail/<pid>/<n>.log)`,
    where <pid> is check.sh's own. A row that runs a check.sh of its own (a
    self-test) can carry that inner run's lines in its output, with another
    pid: the outer pid is the one of the last such line outside a gap's
    quoted lines (its line, the row's times and up to 5 lines of output).
    """
    pid = None
    gap_tail = 0
    for ln in lines:
        if _GAP.match(ln):
            gap_tail = 5
            continue
        if _TIME.match(ln):
            continue
        m = _WHOLE.match(ln)
        if m and gap_tail == 0:
            pid = m.group("pid")
        gap_tail = max(gap_tail - 1, 0)
    return pid


def failed_blocks(text):
    """The failed rows of the log, in its order: (label, whether it failed on
    warnings, the lines the log quotes below it, the path of its whole output
    or None). A FAIL line inside a failed row's quoted output is not a row."""
    lines = [plain(ln) for ln in text.splitlines()]
    pid = outer_pid(lines)
    out = []
    i = 0
    while i < len(lines):
        m = _FAIL.match(lines[i])
        if not m:
            i += 1
            continue
        label, warn, quoted, whole = m.group("label"), bool(m.group("warn")), [], None
        j = i + 1
        if warn:
            while j < len(lines) and (_TIME.match(lines[j]) or _WARNLINE.match(lines[j])):
                quoted.append(lines[j])
                j += 1
        else:
            end = None
            for k in range(j, len(lines)):
                w = _WHOLE.match(lines[k])
                if w and (pid is None or w.group("pid") == pid):
                    end, whole = k, w.group("path")
                    break
            if end is None:
                # no closing line (a log cut, or a FAIL line of another shape):
                # the quoted lines run to the next row's line
                k = j
                while k < len(lines) and not (_FAIL.match(lines[k]) or _ENTRY.match(lines[k])):
                    k += 1
                end = k - 1
            quoted = [ln for ln in lines[j:end + 1] if not _WHOLE.match(ln) and not _TIME.match(ln)]
            j = end + 1
        out.append((label, warn, quoted, whole))
        i = max(j, i + 1)
    return out


def whole_output(path, log_path):
    """The lines of a row's whole output, or None when the file is not there."""
    places = []
    if log_path:
        # beside the log (build/gate-ci.log and build/check-fail/, in the
        # checkout and in the downloaded artifact alike), then below it
        here = os.path.dirname(os.path.abspath(log_path))
        places += [os.path.join(here, path.split("/", 1)[1]), os.path.join(here, path)]
    places.append(path)
    for p in places:
        try:
            with open(p, encoding="utf-8", errors="replace") as f:
                text = f.read(READ)
                lines = text.splitlines()
                if len(text) == READ and lines:
                    lines.pop()  # cut inside a line: a part of a line is not judged
                return [_ANSI.sub("", ln) for ln in lines]
        except OSError:
            continue
    return None


def names_of(names):
    """Test names joined, as many as NAMES characters hold, the rest counted."""
    names = list(dict.fromkeys(names))
    shown = names[:1]
    for name in names[1:]:
        if len(", ".join(shown + [name])) > NAMES:
            break
        shown.append(name)
    out = ", ".join(shown)
    if len(shown) < len(names):
        out += f" and {len(names) - len(shown)} more"
    return out


def order_entries(lines):
    """The failed order runs: one entry each, the first run of every binary
    before the second ones (so that a cut keeps every binary)."""
    runs = []  # [the run's number in its binary, target, kind, command, alone, tests, panics, row]
    first = 0
    for ln in lines:
        m = _ORDER_RUN.match(ln)
        if m:
            how = {"in one thread": "one thread", "on threads": "threads"}.get(m.group("how"))
            kind = f"{how}, seed {m.group('seed')}" if how else "alone"
            runs.append([len(runs) - first, m.group("target"), kind, m.group("cmd"),
                         m.group("alone").split() if not how else [], [], [], None])
            continue
        m = _ORDER_BINARY.match(ln)
        if m:
            if len(runs) == first:
                runs.append([0, m.group(1), "no failed run named", "", [], [], [], None])
            for r in runs[first:]:
                r[7] = m.group(2)
            first = len(runs)
            continue
        if len(runs) > first:
            for pat, names in ((_ORDER_TEST, runs[-1][5]), (_ORDER_PANIC, runs[-1][6])):
                m = pat.match(ln)
                if m:
                    names.append(m.group(1))
    out = []
    for n, target, kind, cmd, alone, tests, panics, row in sorted(runs, key=lambda r: r[0]):
        names = alone or tests
        if names:
            failed = names_of(names)
        else:
            # libtest's own threads are named by their test; `main` is no test
            threads = [p for p in dict.fromkeys(panics) if p not in ("main", "<unnamed>")]
            failed = "no failed test named" + (", panic in thread " + names_of(threads) if threads else "")
        entry = [f"{target} (order run: {kind}): {failed}",
                 f"  the row: {row}" if row else "  the row: not named"]
        if cmd:
            # order.sh ends an empty name filter with a space
            entry.append("  reproduce: " + re.sub(r" +\)$", ")", cmd))
        out.append(entry)
    return out


def test_entries(lines):
    """The failed binaries of a test row with their failed tests; [] when the
    output names none."""
    tests = {}  # binary -> names, in the output's order
    reasons = {}  # cargo_test's label of a failed binary -> why
    current = None
    for ln in lines:
        m = _RUNNING.match(ln)
        if m:
            current = m.group(1)
            continue
        m = _TEST.match(ln)
        if m:
            tests.setdefault(current or "a test binary", []).append(m.group(1))
            continue
        m = _NEXTEST.match(ln)
        if m and m.group(1).split()[0] not in _NEXTEST_OK:
            status = "" if m.group(1) == "FAIL" else f" ({m.group(1)})"
            tests.setdefault(m.group(2), []).append(m.group(3) + status)
            continue
        m = _BINARY.match(ln)
        if m:
            reasons[m.group(1)] = m.group(2)
    out = [[f"{binary}: {names_of(names)}"] for binary, names in tests.items()]
    for label, why in reasons.items():
        # nextest's id of `es3_foo (test)` is `<package>::es3_foo`
        short = label.split(" ", 1)[0]
        if not any(b == label or b.split("::")[-1] == short for b in tests):
            out.append([f"{label}: no failed test named ({why})"])
    return out


def first_with_place(lines, start, skip=None):
    """The first line that `start` matches (and `skip` does not), with the
    place rustc names below it: [line, `  at <file:line:column>`] or None."""
    for i, ln in enumerate(lines):
        if start.match(ln) and not (skip and skip.match(ln)):
            out = [ln.strip()]
            for nxt in lines[i + 1:i + 4]:
                m = _PLACE.match(nxt)
                if m:
                    out.append("  at " + m.group(1))
                    break
            return out
    return None


def row_entries(label, warn, quoted, whole):
    """A failed row's entries (each a list of lines), not yet cleaned."""
    if warn:
        found = first_with_place(quoted, re.compile(r"^warning: "))
        return [["first warning: " + found[0]] + found[1:]] if found else [["no warning line quoted in the log"]]
    head = [] if whole is not None else [["(the row's whole output was not found: only the lines the log quotes were read)"]]
    lines = whole if whole is not None else quoted
    if ORDER_ROW.match(label):
        found = order_entries(lines)
        if found:
            return head + found
    found = test_entries(lines)
    if found:
        return head + found
    error = first_with_place(lines, _ERROR, _ERROR_NOISE)
    if error:
        return head + [["first error: " + error[0]] + error[1:]]
    fails = [ln.strip() for ln in lines if _WORD_FAIL.search(ln)]
    if fails:
        more = f" ({len(fails) - 1} more such line(s))" if len(fails) > 1 else ""
        # whole: clean() cuts it, after it redacted
        return head + [["first line with FAIL: " + fails[0]] + (["  " + more.strip()] if more else [])]
    return head + [["nothing recognised in the row's output (build/check-fail/ of the artifact holds it)"]]


class Cleaner:
    """clean(): a line as it may be published, or None when the redaction
    rules could not be loaded."""

    def __init__(self, texts=(), roots=None, names=None):
        self.classes = self.load()
        found = set(roots if roots is not None else
                    [os.getcwd(), os.environ.get("GITHUB_WORKSPACE", "")])
        for t in texts:
            for m in _ABS.finditer(t):
                r = _CHECK_DIR.match(m.group(0))
                if r:
                    found.add(r.group(1))
        self.roots = sorted({r.rstrip("/") for r in found if r.startswith("/") and r.rstrip("/")},
                            key=len, reverse=True)
        if names is None:
            given = os.environ.get("GATE_FAILURES_NAMES")
            names = given.split() if given is not None else self.machine()
        words = sorted({n for n in names if len(n) >= 3}, key=len, reverse=True)
        self.names = re.compile(r"(?<![A-Za-z0-9_])(?:%s)(?![A-Za-z0-9_])"
                                % "|".join(map(re.escape, words)), re.I) if words else None

    @staticmethod
    def machine():
        out = [socket.gethostname(), socket.gethostname().split(".")[0], os.environ.get("RUNNER_NAME", "")]
        try:
            out.append(getpass.getuser())
        except Exception:  # no name for the uid
            pass
        return out

    @staticmethod
    def load():
        """redaction-scan.py's classes with a regex: [(regex, check)], or None."""
        try:
            spec = importlib.util.spec_from_file_location("redaction_scan", SCAN)
            scan = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(scan)
            try:
                private, _ = scan.load_private(os.path.join(HERE, "..", ".."))
            except Exception:  # a bad private-values file: the public classes still run
                private = {}
            return [(rx, check) for _, _, _, rx, check in scan.build_classes(private) if rx is not None]
        except Exception:
            return None

    def path(self, m):
        p = m.group(0)
        for root in self.roots:
            if p == root:
                return "."
            if p.startswith(root + "/"):
                p = p[len(root) + 1:]
                c = _ORDER_COPY.match(p)
                return "$CARGO_TARGET_DIR/<the row's build>/deps/" + c.group(1) if c else p
        if _RUSTC.match(p):
            return p
        r = _REGISTRY.match(p)
        if r:
            return "<cargo registry>/" + r.group(1)
        # a built binary outside the checkout (the CI's CARGO_TARGET_DIR): what
        # is below the target directory, so that an order run's command can be
        # run where the same row was built
        r = _TARGET.match(p)
        if r:
            return "$CARGO_TARGET_DIR/" + r.group(1)
        r = _ORDER_COPY.match(p)
        if r:
            return "$CARGO_TARGET_DIR/<the row's build>/deps/" + r.group(1)
        return "<outside the repository>/" + p.rstrip("/").rsplit("/", 1)[-1]

    def clean(self, line):
        if self.classes is None:
            return None
        line = _CTRL.sub(" ", _ANSI.sub("", line))
        line = _ABS.sub(self.path, line)
        for rx, check in self.classes:
            line = rx.sub(lambda m: "[redacted]" if check is None or check(m) else m.group(0), line)
        if self.names:
            line = self.names.sub("[redacted]", line)
        line = line.replace("```", "'''")
        return line if len(line) <= LINE else line[:LINE - 12] + " ... (cut)"


def details(text, log_path=None, roots=None, names=None):
    """[(row label, entries, whether it failed on warnings only)] for the
    failed rows of the log `text`, in its order; an entry is a list of lines
    that may be published."""
    blocks = [(label, warn, quoted, whole_output(path, log_path) if path else None)
              for label, warn, quoted, path in failed_blocks(text)]
    cleaner = Cleaner([text] + ["\n".join(w) for _, _, _, w in blocks if w], roots, names)
    out = []
    for label, warn, quoted, whole in blocks:
        if cleaner.classes is None:
            out.append((label, [[WITHHELD]], warn))
            continue
        entries = [[cleaner.clean(ln) for ln in e] for e in row_entries(label, warn, quoted, whole)]
        out.append((cleaner.clean(label), entries, warn))
    return out


def save(found, path):
    """Keep details()'s answer, which is already cleaned, in `path`."""
    with open(path, "w", encoding="utf-8") as f:
        json.dump({"gate-failed-details": 1,
                   "rows": [{"row": label, "entries": entries, "warnings": warn} for label, entries, warn in found]}, f)


def saved(path):
    """What save() kept, as details() gave it, or None when the file is not
    there or is not of that shape."""
    try:
        with open(path, encoding="utf-8") as f:
            rows = json.load(f)["rows"]
        out = []
        for r in rows:
            label, entries, warn = r["row"], r["entries"], r["warnings"]
            if not (isinstance(label, str) and isinstance(warn, bool) and isinstance(entries, list) and
                    all(isinstance(e, list) and all(isinstance(ln, str) and "\n" not in ln for ln in e) for e in entries)):
                return None
            out.append((label, entries, warn))
        return out
    except (OSError, ValueError, KeyError, TypeError):
        return None


def render(found, limit):
    """The rows in the log's order and, below each, its entries, in no more
    than `limit` characters; what does not fit is counted. '' when no row
    failed. The room goes to the rows with a failed test or an error first and
    to those that failed on warnings last, so that a run whose every clippy
    row is red still names its failed tests."""
    if not found:
        return ""
    tail = 80  # the line that counts the rows left out
    blocks, used = {}, 0
    for n, i in enumerate(sorted(range(len(found)), key=lambda i: (found[i][2], i))):
        label, entries, _ = found[i]
        # what is left, in equal parts for the rows left
        share = max(FLOOR, (limit - tail - used) // (len(found) - n))
        block, size, kept = [label], len(label) + 1, 0
        note = 40  # the line that counts the entries cut
        for e in entries:
            text = ["  " + ln for ln in e]
            cost = sum(len(ln) + 1 for ln in text)
            if size + cost + note > share:
                break
            block += text
            size += cost
            kept += 1
        if kept < len(entries):
            block.append(f"  ... {len(entries) - kept} more cut (size limit)")
            size += len(block[-1]) + 1
        if used + size + tail > limit:
            break
        blocks[i] = block
        used += size
    out = [ln for i in sorted(blocks) for ln in blocks[i]]
    if len(blocks) < len(found):
        out.append(f"... {len(found) - len(blocks)} more failed row(s) cut (size limit)")
    return "\n".join(out)


def main(argv):
    limit = 4000
    if "--limit" in argv:
        i = argv.index("--limit")
        limit = int(argv[i + 1])
        del argv[i:i + 2]
    path = argv[1] if len(argv) > 1 else "build/gate-ci.log"
    try:
        with open(path, encoding="utf-8", errors="replace") as f:
            text = f.read()
    except OSError:
        text = ""
    print(render(details(text, path), limit))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
