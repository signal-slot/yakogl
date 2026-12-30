#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Report builder for a STM32MP257F-DK standalone board record (plan #362).

    python3 -I tools/mp2s_report.py [--image NAME] [--count 1-9] RECORD_DIR

RECORD_DIR is records/stm32mp257f-dk/<stamp>-standalone-...-<sha8>/ (the
name shape of tools/board.sh's record directories, <date>-<time>-<name>-
<sha8>).

The image name and the boot count N of `default <image> N` come from the
record:
  count: "mp2s_left=N" of env-default.txt, "default set for N boots" of
      default.txt (the runner's output), "VERDICT: PASS N image boot(s)" of
      a verdict file; those that are there must agree;
  image: the line "mp2s-session: image: <name>" of session.txt
      (tools/mp2s_session.sh); in a record without it (an older one), a
      console log's banner of an image known to this tool (mp2_hello's).
--count gives a count the record does not hold. --image gives the name, and
overrides the recorded one. With the name or the count in neither place, a
--count that contradicts the record, or an --image that contradicts the
console's banner, the tool writes no report: it does not guess.

The report goes to stdout as Markdown:

  (a) the record name and the commit sha8 taken from it;
  (b) the verdict lines of every *verdict*.txt and *.verdict file: each line
      that starts with "verdict:" (any case, as mp2s_console_watch.py's
      "verdict: ok" and mp2s_record_check.py's "VERDICT: PASS ..."), "PASS",
      "FAIL", "ok " or "not ok ";
  (c) the console lines of docs/notes/stm32mp257f-dk-standalone.md section 7
      ("mp2s: ..." lines), ST's "SCRIPT FAILED: continuing..." and the first
      Linux login prompt after "boots left 0", each with its file and line
      number, read from the record's console log: console.log (the stamped
      log of mp2s_console_watch.py) when it holds an "mp2s:" line, else the
      first *.log that does. The login prompt is looked for in that log
      first, then in the others (raw.log). "boots left N-1" down to "boots
      left 0" and the login prompt are required;
  (d) the sha256 comparison of the stock boot files from a before / after
      pair (sha256sum format: boot-before.txt / boot-after.txt, the names of
      the note's step 2 and 7, or *manifest-before* / *manifest-after*) or
      else a *manifest*diff* file
      (a unified diff of sha256sum lines; no "-"/"+" entry means identical):
      "stock boot files byte-identical: yes/no" and the files that differ.
      Our own files (under yakogl/standalone/) are listed apart, not counted;
  (e) draft comment texts for issues #1281 and #7. Nothing is posted.

The record layout is not final: every file-name pattern is a constant below.

Redaction: IP addresses (v4 and v6), MAC addresses, host names (the login
prompt's host, user@host, dotted names with a network suffix), /dev/tty* and
/dev/serial/* paths, USB serial numbers ("serial: ...", "SerialNumber=...")
and the literal values of BOARD_HOST, BOARD_UART and BOARD_SERIAL from the
environment are replaced with <redacted>; the report's last line counts the
replacements.

Exit: 0 for a complete record (also when it shows a failure: the verdict is
in the text), 3 when a part is missing (each printed as "missing: <what>";
for the image name or the count, or record files that disagree about the
count, a message on stderr and no report), 64 for a usage error (also an
option that contradicts the record).
"""
import glob
import ipaddress
import os
import re
import sys

# Record layout (not final: plan #362's session-driver fixes it).
VERDICT_GLOBS = ("*verdict*.txt", "*.verdict")
CONSOLE_GLOBS = ("console.log", "*.log")
MANIFEST_BEFORE_GLOBS = ("boot-before*", "*manifest-before*")
MANIFEST_AFTER_GLOBS = ("boot-after*", "*manifest-after*")
MANIFEST_DIFF_GLOBS = ("*manifest*diff*",)
# Where the record holds N of `default <image> N`.
COUNT_SOURCES = (
    (("env-default.txt",), re.compile(r"^mp2s_left=([1-9])$")),
    (("default.txt",), re.compile(r"\bdefault set for ([1-9]) boots\b")),
    (VERDICT_GLOBS, re.compile(r"^VERDICT: PASS ([1-9]) image boot\(s\)")),
)
# The image's name as the session driver records it.
NAME_FILE = "session.txt"
RECORDED_IMAGE_RX = re.compile(r"^mp2s-session: image: ([A-Za-z0-9._+-]+)$")
# Console banners by which an image names itself.
IMAGE_BANNERS = (("mp2_hello", re.compile(r"mp2_hello: stm32mp257f_dk, console")),)
COUNT_WORDS = ("one", "two", "three", "four", "five", "six", "seven", "eight", "nine")
# Files the runner itself puts under /boot: not stock boot files.
OWN_FILE_RX = re.compile(r"(^|/)yakogl/standalone(/|$)")
# <stamp>-standalone[-...]-<sha8>
NAME_RX = re.compile(r"^(?P<stamp>.+?)-standalone(?:-.*)?-(?P<sha8>[0-9a-f]{8})$")

VERDICT_PREFIXES = ("PASS", "FAIL", "ok ", "not ok ")

# Section 7 "Console lines" of docs/notes/stm32mp257f-dk-standalone.md, with
# the wording of driver/tools/mp2-standalone/mp2-standalone.cmd.
CONTRACT_RX = [
    re.compile(p)
    for p in (
        r"mp2s: undo: setenv mp2s_left 0; saveenv; boot",
        r"mp2s: no default set, back to the distro loop",
        r"mp2s: refused: .*, booting Linux",
        r"mp2s: default /yakogl/standalone/default\.bin, boots left \d+",
        r"mp2s: default /yakogl/standalone/default\.bin, forever",
        r"mp2s: saveenv failed, booting Linux",
        r"mp2s: default used up, booting Linux",
        r"mp2s: loaded \S+ bytes at \S+, RAM footprint 0x[0-9a-fA-F]+ of the \S+-byte window",
        r"mp2s: go \S+",
        r"mp2s: the image returned, booting Linux",
        r"SCRIPT FAILED: continuing\.\.\.",
    )
]
LEFT_FMT = r"mp2s: default \S+, boots left %d\b"
# A console line may carry mp2s_console_watch.py's "<unix time> " stamp.
STAMP = r"(?:\d+(?:\.\d+)?\s+)?"
LOGIN_RX = re.compile(r"^\s*" + STAMP + r"(\S+) login:")

SHA_LINE_RX = re.compile(r"^([0-9a-fA-F]{64}) [ *](.+)$")

REDACTED = "<redacted>"
ANSI_RX = re.compile(r"\x1b\[[0-9;?]*[A-Za-z]|[\x00-\x08\x0b-\x1f\x7f]")
IPV4_RX = re.compile(r"(?<![\d.])(?:\d{1,3}\.){3}\d{1,3}(?!\d)(?!\.\d)")
IPV6_RX = re.compile(r"(?<![\w:])[0-9A-Fa-f:]*::?[0-9A-Fa-f:.]*[0-9A-Fa-f](?![\w:])")
MAC_RX = re.compile(r"(?<![\w:])(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}(?![\w:])")
TTY_RX = re.compile(r"/dev/(?:tty|serial/|cu\.)\S*")
SERIAL_RX = re.compile(r"(?i)(\b(?:i?serial(?:[ _]?(?:number|no))?|sn)\s*[:=]\s*)([^\s,;]+)")
USERHOST_RX = re.compile(r"\b([A-Za-z_][\w.-]*)@([A-Za-z0-9][\w.-]*)")
FQDN_RX = re.compile(
    r"\b(?:[A-Za-z0-9](?:[A-Za-z0-9-]*[A-Za-z0-9])?\.)+"
    r"(?:local|lan|home|internal|localdomain|ts\.net|com|net|org|io|dev|cloud|jp)\b"
)
ENV_SECRETS = ("BOARD_HOST", "BOARD_UART", "BOARD_SERIAL")

USAGE = "usage: python3 -I tools/mp2s_report.py [--image NAME] [--count 1-9] RECORD_DIR"


class Refused(Exception):
    def __init__(self, message, rc):
        super().__init__(message)
        self.rc = rc


class Redactor:
    def __init__(self, env):
        self.count = 0
        self.literals = sorted(
            {env[k] for k in ENV_SECRETS if env.get(k) and len(env[k]) >= 3},
            key=len,
            reverse=True,
        )

    def _sub(self, rx, text, repl=None):
        def f(m):
            out = repl(m) if repl else REDACTED
            if out != m.group(0):
                self.count += 1
            return out

        return rx.sub(f, text)

    def _ip(self, m):
        try:
            ipaddress.ip_address(m.group(0))
        except ValueError:
            return m.group(0)
        return REDACTED

    def line(self, text, console=False):
        text = ANSI_RX.sub("", text)
        for lit in self.literals:
            n = text.count(lit)
            if n:
                self.count += n
                text = text.replace(lit, REDACTED)
        if console:
            m = LOGIN_RX.match(text)
            if m and m.group(1) != REDACTED:
                self.count += 1
                text = text[: m.start(1)] + REDACTED + text[m.end(1):]
        text = self._sub(TTY_RX, text)
        text = self._sub(MAC_RX, text)
        text = self._sub(IPV4_RX, text, self._ip)
        text = self._sub(IPV6_RX, text, self._ip)
        text = self._sub(SERIAL_RX, text, lambda m: m.group(1) + REDACTED)
        text = self._sub(USERHOST_RX, text, lambda m: m.group(1) + "@" + REDACTED)
        text = self._sub(FQDN_RX, text)
        return text


def find(d, patterns, exclude=None):
    out = []
    for p in patterns:
        for f in sorted(glob.glob(os.path.join(glob.escape(d), p))):
            if os.path.isfile(f) and f not in out and not (exclude and exclude(f)):
                out.append(f)
    return out


def read_lines(path):
    with open(path, "rb") as f:
        data = f.read()
    return data.decode("utf-8", "replace").replace("\r\n", "\n").replace("\r", "\n").split("\n")


def read_manifest(path):
    entries = {}
    for ln in read_lines(path):
        m = SHA_LINE_RX.match(ln.strip())
        if m:
            entries[m.group(2)] = m.group(1).lower()
    return entries


def compare(before, after):
    """(differing stock paths with a reason, differing own paths)."""
    stock, own = [], []
    for p in sorted(set(before) | set(after)):
        if p not in after:
            why = "removed"
        elif p not in before:
            why = "added"
        elif before[p] != after[p]:
            why = "changed"
        else:
            continue
        (own if OWN_FILE_RX.search(p) else stock).append((p, why))
    return stock, own


def diff_entries(path):
    before, after = {}, {}
    for ln in read_lines(path):
        if ln.startswith(("---", "+++")) or not ln[:1] in ("-", "+"):
            continue
        m = SHA_LINE_RX.match(ln[1:].strip())
        if m:
            (before if ln[0] == "-" else after)[m.group(2)] = m.group(1).lower()
    # A path on one side only of a diff was added or removed; on both, changed.
    return before, after


def record_count(d, option):
    found = {}  # N -> the files that say it
    for patterns, rx in COUNT_SOURCES:
        for f in find(d, patterns):
            for ln in read_lines(f):
                m = rx.search(ln.strip())
                if m:
                    found.setdefault(int(m.group(1)), []).append(os.path.basename(f))
    said = "; ".join("%d in %s" % (n, ", ".join(sorted(set(fs)))) for n, fs in sorted(found.items()))
    if len(found) > 1:
        raise Refused("the record's files disagree about the boot count: %s" % said, 3)
    if option is not None and found and option not in found:
        raise Refused("--count %d contradicts the record: %s" % (option, said), 64)
    if option is None and not found:
        raise Refused(
            "the record does not hold the boot count (env-default.txt, default.txt or a "
            "'VERDICT: PASS N image boot(s)' line): pass --count N", 3)
    return option if option is not None else next(iter(found))


def record_image(d, option):
    lines = [ANSI_RX.sub("", ln) for f in find(d, CONSOLE_GLOBS) for ln in read_lines(f)]
    found = [name for name, rx in IMAGE_BANNERS if any(rx.search(ln) for ln in lines)]
    if len(found) > 1:
        raise Refused("the console shows more than one image's banner: %s" % ", ".join(found), 3)
    if option is not None and found and option != found[0]:
        raise Refused("--image %s contradicts the console's banner of %s" % (option, found[0]), 64)
    if option is not None:
        return option
    for f in find(d, (NAME_FILE,)):
        for ln in read_lines(f):
            m = RECORDED_IMAGE_RX.match(ln.strip())
            if m:
                return m.group(1)
    if not found:
        raise Refused("the record does not name the image: pass --image NAME", 3)
    return found[0]


def build(d, env, image=None, count=None):
    count = record_count(d, count)
    image = record_image(d, image)
    left_labels = ["boots left %d" % k for k in range(count - 1, -1, -1)]
    labels = left_labels + ["Linux login"]
    red = Redactor(env)
    missing = []
    out = []
    rel = lambda f: os.path.basename(f)  # noqa: E731

    # (a)
    name = os.path.basename(os.path.normpath(d))
    m = NAME_RX.match(name)
    sha8 = m.group("sha8") if m else None
    out.append("# DK standalone record: `%s`" % red.line(name))
    out.append("")
    out.append("## Record")
    out.append("")
    out.append("- record: `%s`" % red.line(name))
    if sha8:
        out.append("- commit: `%s`" % sha8)
    else:
        missing.append("commit sha8 in the record name (<stamp>-standalone-...-<sha8>)")
        out.append("- missing: commit sha8 in the record name")
    out.append("")

    # (b)
    out.append("## Verdicts")
    out.append("")
    vfiles = find(d, VERDICT_GLOBS)
    verdicts = []
    for f in vfiles:
        for ln in read_lines(f):
            s = ln.strip()
            if s.startswith(VERDICT_PREFIXES) or s.lower().startswith("verdict:"):
                verdicts.append((rel(f), red.line(s)))
    if not vfiles:
        missing.append("verdict file (%s)" % ", ".join(VERDICT_GLOBS))
        out.append("- missing: verdict file (%s)" % ", ".join(VERDICT_GLOBS))
    elif not verdicts:
        missing.append("verdict lines in %s" % ", ".join(rel(f) for f in vfiles))
        out.append("- missing: verdict lines in %s" % ", ".join(rel(f) for f in vfiles))
    for f, s in verdicts:
        out.append("- `%s`: `%s`" % (f, s))
    out.append("")

    # (c)
    out.append("## Console (section 7 contract)")
    out.append("")
    logs = find(d, CONSOLE_GLOBS)
    hits = []  # (file, lineno, raw), from one log only
    logins = []  # that log's prompts first, then the other logs'
    scanned = {}
    for f in logs:
        scanned[f] = [ANSI_RX.sub("", ln) for ln in read_lines(f)]
    main_log = next(
        (f for f in logs if any(rx.search(ln) for ln in scanned[f] for rx in CONTRACT_RX)),
        logs[0] if logs else None,
    )
    for f in ([main_log] if main_log else []) + [x for x in logs if x != main_log]:
        for i, clean in enumerate(scanned[f], 1):
            if f == main_log and any(rx.search(clean) for rx in CONTRACT_RX):
                hits.append((rel(f), i, clean))
            if LOGIN_RX.match(clean):
                logins.append((rel(f), i, clean))
    pos = {}
    if not logs:
        missing.append("console log (%s)" % ", ".join(CONSOLE_GLOBS))
        out.append("- missing: console log (%s)" % ", ".join(CONSOLE_GLOBS))
    else:
        order = {rel(main_log): 0}
        for x in logs:
            order.setdefault(rel(x), len(order))
        key = lambda h: (order[h[0]], h[1])  # noqa: E731
        for k, label in zip(range(count - 1, -1, -1), left_labels):
            rx = re.compile(LEFT_FMT % k)
            h = next((h for h in hits if rx.search(h[2])), None)
            if h:
                pos[label] = h
        # In another log than the main one, line numbers do not compare: a
        # prompt there counts as after "boots left 0".
        after0 = [h for h in logins if "boots left 0" in pos and key(h) > key(pos["boots left 0"])]
        login = (after0 or logins or [None])[0]
        if login:
            pos["Linux login"] = login
        for f, i, ln in sorted(hits + ([login] if login else []), key=key):
            out.append("- `%s:%d`: `%s`" % (f, i, red.line(ln.strip(), console=True)))
        for label in labels:
            if label not in pos:
                missing.append("console line '%s'" % label)
                out.append("- missing: console line '%s'" % label)
        if len(pos) == len(labels):
            ordered = all(key(pos[a]) < key(pos[b]) for a, b in zip(labels, labels[1:]))
            out.append("- order %s: %s" % (", ".join(labels), "yes" if ordered else "no"))
    out.append("")

    # (d)
    out.append("## Stock boot files (sha256)")
    out.append("")
    diffs = find(d, MANIFEST_DIFF_GLOBS)
    befores = find(d, MANIFEST_BEFORE_GLOBS, lambda f: f in diffs)
    afters = find(d, MANIFEST_AFTER_GLOBS, lambda f: f in diffs)
    pair = None
    for b in befores:
        twin = os.path.join(os.path.dirname(b), rel(b).replace("before", "after"))
        if twin in afters:
            pair = (b, twin)
            break
    if pair is None and len(befores) == 1 and len(afters) == 1:
        pair = (befores[0], afters[0])
    identical = None
    if pair:
        stock, own = compare(read_manifest(pair[0]), read_manifest(pair[1]))
        src = "`%s` against `%s`" % (rel(pair[0]), rel(pair[1]))
    elif diffs:
        stock, own = compare(*diff_entries(diffs[0]))
        src = "`%s`" % rel(diffs[0])
    if pair or diffs:
        identical = not stock
        out.append("- from %s" % red.line(src))
        out.append("- stock boot files byte-identical: %s" % ("yes" if identical else "no"))
        for p, why in stock:
            out.append("  - differs (%s): `%s`" % (why, red.line(p)))
        for p, why in own:
            out.append("  - ours, not counted (%s): `%s`" % (why, red.line(p)))
    else:
        what = "sha256 manifest (%s with %s, or %s)" % (
            ", ".join(MANIFEST_BEFORE_GLOBS),
            ", ".join(MANIFEST_AFTER_GLOBS),
            ", ".join(MANIFEST_DIFF_GLOBS),
        )
        missing.append(what)
        out.append("- missing: %s" % what)
    out.append("")

    # (e)
    failed = [s for _, s in verdicts if s.startswith(("FAIL", "not ok "))]
    failed += [
        s for _, s in verdicts
        if s.lower().startswith("verdict:") and s.split(":", 1)[1].strip().split()[:1] not in (["ok"], ["pass"], ["PASS"])
    ]
    problems = list(failed)
    if identical is False:
        problems.append("stock boot files differ: " + ", ".join("`%s`" % red.line(p) for p, _ in stock))
    if len(pos) == len(labels) and not ordered:
        problems.append("console lines out of order")
    met = not missing and not problems
    result = "met" if met else ("incomplete record" if missing else "not met")
    where = lambda k: "`%s:%d`" % pos[k][:2] if k in pos else "missing"  # noqa: E731

    what = "`default %s %d`" % (red.line(image), count)
    counted = "%s counted boot%s" % (COUNT_WORDS[count - 1], "" if count == 1 else "s")
    c1281 = [
        "DK standalone boot (plan #362, board-run): %s from the" % what,
        "DK's own microSD, record `%s` at commit `%s`." % (red.line(name), sha8 or "missing"),
        "",
        "- console: %s, OpenSTLinux login at %s"
        % (", ".join("`%s` at %s" % (k, where(k)) for k in left_labels), where("Linux login")),
        "- stock boot files byte-identical: %s"
        % ({True: "yes", False: "no", None: "missing"}[identical]),
    ]
    c1281 += ["- verdict: `%s`" % s for _, s in verdicts]
    c1281 += ["- problem: %s" % p for p in problems]
    c1281 += ["- missing: %s" % w for w in missing]
    c1281 += ["", "Result: %s." % result]
    c7 = [
        "Stage 5, STM32MP257F-DK: criterion 'a standalone boot from its own storage'",
        "(docs/standalone-boot.md): %s. Record `%s` (commit `%s`) of %s"
        % (result, red.line(name), sha8 or "missing", what),
        "(%s, then OpenSTLinux by itself); stock boot files byte-identical: %s."
        % (counted, {True: "yes", False: "no", None: "missing"}[identical]),
        "Details in #1281.",
    ]
    out.append("## Draft comment for #1281 (not posted)")
    out.append("")
    out += ["> " + ln if ln else ">" for ln in c1281]
    out.append("")
    out.append("## Draft comment for #7 (not posted)")
    out.append("")
    out += ["> " + ln if ln else ">" for ln in c7]
    out.append("")

    # Safety net over the whole text (generic patterns only).
    text = "\n".join(red.line(ln) for ln in out)
    text += "\nredactions: %d (replaced with %s)\n" % (red.count, REDACTED)
    return text, (3 if missing else 0)


def parse_args(args):
    """(record dir, image or None, count or None); ValueError on a usage error."""
    opts = {"--image": None, "--count": None}
    dirs = []
    it = iter(args)
    for a in it:
        key, eq, value = a.partition("=")
        if key in opts:
            if not eq:
                value = next(it, "")
            if not value or opts[key] is not None:
                raise ValueError("%s takes one value, once" % key)
            opts[key] = value
        elif a.startswith("-"):
            raise ValueError("unknown option %s" % a)
        else:
            dirs.append(a)
    if len(dirs) != 1:
        raise ValueError("")
    count = opts["--count"]
    if count is not None:
        if count not in [str(n) for n in range(1, 10)]:
            raise ValueError("--count is 1 to 9")
        count = int(count)
    image = opts["--image"]
    if image is not None and (not image.isprintable() or "`" in image):
        raise ValueError("--image is one line without a backquote")
    return dirs[0], image, count


def main(argv):
    if len(argv) == 2 and argv[1] in ("-h", "--help"):
        print(USAGE)
        return 0
    try:
        d, image, count = parse_args(argv[1:])
    except ValueError as e:
        if str(e):
            print("mp2s_report: %s" % e, file=sys.stderr)
        print(USAGE, file=sys.stderr)
        return 64
    if not os.path.isdir(d):
        print("mp2s_report: not a directory: %s" % d, file=sys.stderr)
        print(USAGE, file=sys.stderr)
        return 64
    try:
        text, rc = build(d, os.environ, image, count)
    except Refused as e:
        print("mp2s_report: %s" % Redactor(os.environ).line(str(e)), file=sys.stderr)
        return e.rc
    sys.stdout.write(text)
    return rc


if __name__ == "__main__":
    sys.exit(main(sys.argv))
