#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Redaction scan of a revision's tree, or of what new commits bring.

The classes below, as a scan anyone can re-run on any commit without a
checkout:

    tools/release/redaction-scan.py [REV]       scan REV's tree (default HEAD):
                                                the release and the gate
    tools/release/redaction-scan.py --since BASE [REV]
                                                scan what BASE..REV brings:
                                                before a push
    tools/release/redaction-scan.py --self-test  run the fixtures

(The tree scan is release checklist line 8.)

--since BASE (before a push, BASE is origin/main) is for one question: does
anything private leave with the new commits? It reads
  - every (path, blob) of each commit in BASE..REV that the commit does not
    have from a parent and BASE's tree does not have, each pair once however
    many commits hold it, so what a commit adds and a later one removes is
    still read (it is pushed too);
  - those paths, and the messages of those commits (not their author and
    committer lines). A hit in a message is printed, and matched by allow
    rules, as `commit-message/<sha>`.
What BASE or a parent already holds has left before and is not read again.
A change of the scanner or of its allow file can turn such a blob into a
finding, so REV's whole tree is read as well when a new commit changes either
file, or the one in use differs from BASE's. A change of the private values
is not seen: run the tree scan after one.

The tree of REV is read with `git ls-tree` and `git cat-file` (binary files
skipped, as `git grep -I` does), without third_party/ (vendored upstream
sources, kept as upstream published them).

Classes (severity H or M is a finding, L is information):

  home-path      M  /home/<name>, /Users/<name>
  private-ipv4   H  10/8, 172.16/12, 192.168/16, 100.64/10 (tailnet), 169.254/16,
                    as whole addresses (not section numbers such as 13.10.3.1.2,
                    nor a dEQP release such as vulkan-cts-1.4.6.2-555-g<hex>)
  ipv6-local     H  IPv6 link-local (fe80::/10) and ULA (fc00::/7)
  som-serial     M  verdin-(am62p|imx8mp|imx95)-<8 hex> host names
  usb-serial     M  'Serial#' (with or without ':' / '=') then a serial value
  bridge-port    H  serial-bridge ports 3593x (x one digit)
  tailnet-dns    H  <name>.ts.net
  token          H  ghp_, github_pat_, gho_, AKIA, xox?-, AIza, sk- token shapes,
                    PEM private-key headers
  password       H  (password|passwd|passphrase|pwd|secret|api_key)[:=]<value>
                    (not a `==` comparison)
  email          M  e-mail addresses (upstream authors: information, by the
                    allow file)
  lab-layout     L  the lab's checkout layout ($HOME/com/github/..., the
                    non-public yakogl-in-rust checkout)
  owner-login    H  private: the owner's login, whole word, any case
  login-at-host  H  private: <login>@<host> for root and the private logins
  lab-host       M  private: lab machine names (runners, laptop, Pi 4
                    resource, bridge hosts), whole words, any case

Private values never live in the tree. They come from the environment
variable YAKOGL_REDACTION_PRIVATE, or from the file named by
YAKOGL_REDACTION_PRIVATE_FILE (which must lie outside the scanned
repository). The format is one `class: value` per line; `#` starts a
comment that runs to the end of the line (a `;` or `:` in it is comment
text), and in the variable only, `;` also separates entries on a line. A
value may be quoted; an unknown class or an entry without a value stops the
scan (exit 2) with the line number, never the entry's text:

    owner-login: <the owner's login>
    login: <a lab, farm or vendor-image login>     (repeatable)
    lab-host: <a runner, laptop, resource or bridge host name>  (repeatable)
    public-name: <the owner's public name>  (repeatable; an owner-login hit
                 inside it is a look-alike)

With neither set, the private classes are reported as "not run", never as
passed. login-at-host still checks root@<host>.

Look-alikes are dropped by tools/release/redaction-scan.allow (the file next
to this script; --allow FILE replaces it). A rule line is

    action | class | path glob | regex | reason

action `drop` (a look-alike, not counted) or `info` (listed as information,
not a finding); class `*` means any class; the glob is fnmatch over the
whole path (`*` matches across `/`); the regex is searched in the line and
drops a hit its match overlaps. Rules list patterns, never
secrets.

Every value is printed masked: first character, `***`, the
length, e.g. `t***[6]`; both sides of an `@` are masked separately. Every
line the tool prints (paths, hits, the revision, error messages) masks any
private value in it the same way, in any case and inside longer words.

Each file's path is scanned as well as its lines (binary files included),
since the path is published too: a hit in the path is printed as
`<path>:path`, e.g. a lab host's name in a file name is a lab-host finding
even when the file's text never names it.

Exit status:
  0  every class ran and there is no H/M finding
  1  at least one H/M finding (even when private classes did not run)
  2  usage error, a bad allow or private-values file, or a git error
  3  no finding, but the private classes did not run (no private values)
"""

import argparse
import fnmatch
import os
import re
import shutil
import subprocess
import sys
import tempfile

HERE = os.path.dirname(os.path.abspath(__file__))
REPO_ALLOW = os.path.join(HERE, "redaction-scan.allow")
SCANNER_PATH = "tools/release/redaction-scan.py"
ALLOW_PATH = "tools/release/redaction-scan.allow"
MESSAGE_PATH = "commit-message/"
EXCLUDE_PREFIXES = ("third_party/",)
ENV_VALUES = "YAKOGL_REDACTION_PRIVATE"
ENV_FILE = "YAKOGL_REDACTION_PRIVATE_FILE"
PRIVATE_KEYS = ("owner-login", "public-name", "login", "lab-host")
FINDING = ("H", "M")

EXIT_OK, EXIT_FINDING, EXIT_ERROR, EXIT_NOT_RUN = 0, 1, 2, 3


class ScanError(Exception):
    pass


# --- classes ----------------------------------------------------------------

def _octets(m):
    return [int(m.group(i)) for i in range(1, 5)]


# A dEQP release in a console's banner is a dotted quad too:
# 'dEQP Core vulkan-cts-1.4.6.2-555-g93bca018...'. It is a version when
# 'vulkan-cts-' comes right before it, or when the line names dEQP and a
# git-describe tail '-<n>-g<hex>' follows it.
DEQP_VERSION_BEFORE = re.compile(r"vulkan-cts-$", re.I)
DEQP_VERSION_AFTER = re.compile(r"-\d+-g[0-9a-f]{7,40}(?![0-9A-Za-z])")
DEQP_LINE = re.compile(r"dEQP|vulkan-cts", re.I)


def deqp_version(m):
    line = m.string
    if DEQP_VERSION_BEFORE.search(line, 0, m.start()):
        return True
    return bool(DEQP_LINE.search(line) and DEQP_VERSION_AFTER.match(line, m.end()))


def private_ipv4(m):
    a, b, c, d = _octets(m)
    if max(a, b, c, d) > 255 or deqp_version(m):
        return False
    return (a == 10 or (a == 172 and 16 <= b <= 31) or (a == 192 and b == 168)
            or (a == 100 and 64 <= b <= 127) or (a == 169 and b == 254))


def ipv6_local(m):
    # At least two groups after the prefix, or a `::`: "fd00:" in a hex dump
    # or "fe80:" as a label is not an address.
    rest = m.group(0)
    return "::" in rest or rest.count(":") >= 3


FAKE_SERIAL = re.compile(r"(\w)\1*|FAKE\w*|0?123456\w*", re.I)


def usb_serial(m):
    # An obviously fake value (all one character such as 00000000, FAKE0001,
    # 12345678...) is a fixture, not a serial number.
    return not FAKE_SERIAL.fullmatch(m.group("v"))


def som_serial(m):
    return True


TOKEN_RE = (
    r"ghp_[A-Za-z0-9]{36}|github_pat_[A-Za-z0-9_]{22,}|gho_[A-Za-z0-9]{36}"
    r"|AKIA[0-9A-Z]{16}|xox[abprs]-[A-Za-z0-9-]{10,}|AIza[0-9A-Za-z_-]{35}"
    r"|(?<![A-Za-z0-9_-])sk-[A-Za-z0-9_-]{20,}"
    r"|-----BEGIN (?:RSA |EC |DSA |OPENSSH |ENCRYPTED |PGP )?PRIVATE KEY")

# (key, title, severity, regex, flags, extra check or None)
PUBLIC_CLASSES = [
    ("home-path", "Home path", "M",
     r"/(?:home|Users)/[A-Za-z0-9_.-]+", 0, None),
    ("private-ipv4", "Private / tailnet IPv4", "H",
     r"(?<![\d.])(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})(?!\d|\.\d)", 0,
     private_ipv4),
    ("ipv6-local", "IPv6 link-local / ULA", "H",
     r"(?<![0-9A-Fa-f:])(?:fe[89ab][0-9a-f]|f[cd][0-9a-f]{2}):[0-9a-f:]*[0-9a-f]",
     re.I, ipv6_local),
    ("som-serial", "SoM serial in a host name", "M",
     r"verdin-(?:am62p|imx8mp|imx95)-[0-9a-fA-F]{8}(?![0-9A-Za-z])", 0, None),
    ("usb-serial", "Board serial number after 'Serial#'", "M",
     r"(?<![\w#])[Ss]erial#[ \t]*[:=]?[ \t]*(?=[A-Za-z0-9]*\d)(?P<v>[A-Za-z0-9]+)",
     0, usb_serial),
    ("bridge-port", "Serial-bridge port", "H",
     r"(?<!\d)3593\d(?!\d)", 0, None),
    ("tailnet-dns", "Tailnet DNS name", "H",
     r"[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.ts\.net(?![A-Za-z0-9-])", 0, None),
    ("token", "Token / key", "H", TOKEN_RE, 0, None),
    ("password", "Password / secret value", "H",
     r"(?:password|passwd|passphrase|pwd|secret|api_?key)\s*[:=](?!=)\s*"
     r"[\"']?(?P<v>[^\s\"',;)}\]]+)", re.I, None),
    ("email", "E-mail address", "M",
     r"[A-Za-z0-9._%+-]+@[A-Za-z0-9-]+(?:\.[A-Za-z0-9-]+)*\.[A-Za-z]{2,}"
     r"(?![A-Za-z0-9-])", 0, None),
    ("lab-layout", "Lab checkout layout", "L",
     r"(?:\$HOME|\$\{HOME\}|~)/com/github/[A-Za-z0-9_.-]+|yakogl-in-rust", 0,
     None),
]

# Substrings without which a class's regex cannot match: each is a literal
# of the regex that every match contains, compared case-sensitively, so only
# for regexes without re.I or for characters with no other case (':', '@').
# A line, or a whole file, that holds none of a class's substrings is not
# searched for that class; the regex still decides every match. Searching
# every line with every regex took minutes over the tree (#25946).
NEEDLES = {
    "home-path": ("/home/", "/Users/"),
    "private-ipv4": (".",),
    "ipv6-local": (":",),
    "som-serial": ("verdin-",),
    "usb-serial": ("Serial#", "serial#"),
    "bridge-port": ("3593",),
    "tailnet-dns": (".ts.net",),
    "token": ("ghp_", "github_pat_", "gho_", "AKIA", "xox", "AIza", "sk-",
              "-----BEGIN "),
    "password": (":", "="),
    "email": ("@",),
    "lab-layout": ("/com/github/", "yakogl-in-rust"),
    "login-at-host": ("@",),
}

PRIVATE_TITLES = {
    "owner-login": ("Owner login", "H"),
    "login-at-host": ("Login at a real host", "H"),
    "lab-host": ("Lab machine name", "M"),
}
CLASS_ORDER = [c[0] for c in PUBLIC_CLASSES[:2]] + [
    "ipv6-local", "owner-login", "login-at-host", "lab-host"] + [
    c[0] for c in PUBLIC_CLASSES[3:]]
ALL_CLASSES = {c[0] for c in PUBLIC_CLASSES} | set(PRIVATE_TITLES)


def word_alternation(values):
    vals = sorted({v for v in values if v}, key=len, reverse=True)
    return "|".join(re.escape(v) for v in vals)


def build_classes(private):
    """[(key, title, severity, compiled regex or None, check)]; None = not run."""
    out = {}
    for key, title, sev, rx, flags, check in PUBLIC_CLASSES:
        out[key] = (key, title, sev, re.compile(rx, flags), check)
    owner = private.get("owner-login", [])
    logins = private.get("login", [])
    hosts = private.get("lab-host", [])
    t, s = PRIVATE_TITLES["owner-login"]
    out["owner-login"] = (
        "owner-login", t, s,
        re.compile(r"(?<![A-Za-z0-9])(?:%s)(?![A-Za-z0-9])"
                   % word_alternation(owner), re.I) if owner else None, None)
    t, s = PRIVATE_TITLES["login-at-host"]
    alt = word_alternation(["root"] + owner + logins)
    out["login-at-host"] = (
        "login-at-host", t, s,
        re.compile(r"(?<![A-Za-z0-9._%+-])(?:" + alt +
                   r")@[A-Za-z0-9][A-Za-z0-9.-]*(?![A-Za-z0-9])", re.I), None)
    t, s = PRIVATE_TITLES["lab-host"]
    out["lab-host"] = (
        "lab-host", t, s,
        re.compile(r"(?<![A-Za-z0-9])(?:%s)(?![A-Za-z0-9])"
                   % word_alternation(hosts), re.I) if hosts else None, None)
    return [out[k] for k in CLASS_ORDER]


# --- private values and allow rules -----------------------------------------

def parse_private(text, origin, semicolons):
    """{class: [values]} of `class: value` lines.

    The comment (`#` to the end of the line) goes first, so a `;` or a `:`
    inside it never makes an entry; then, with SEMICOLONS (the variable),
    `;` separates entries on a line. Values keep their inner spaces.
    """
    vals = {}
    text = text.lstrip("﻿")
    for n, raw in enumerate(text.splitlines(), 1):
        line = raw.split("#", 1)[0]
        for entry in (line.split(";") if semicolons else [line]):
            entry = entry.strip()
            if not entry:
                continue
            key, sep, value = entry.partition(":")
            key, value = key.strip().lower(), value.strip()
            if len(value) >= 2 and value[0] == value[-1] and value[0] in "\"'":
                value = value[1:-1].strip()
            if not sep or key not in PRIVATE_KEYS or not value:
                # Never echo the entry: it may hold a private value.
                raise ScanError("%s: line %d: an entry is not `class: value` "
                                "with class one of %s"
                                % (origin, n, ", ".join(PRIVATE_KEYS)))
            if value not in vals.get(key, []):
                vals.setdefault(key, []).append(value)
    return vals


def load_private(repo_top):
    """(values, source) from the environment; ({}, None) when neither is set."""
    text = os.environ.get(ENV_VALUES)
    if text:
        return parse_private(text, ENV_VALUES, True), ENV_VALUES
    path = os.environ.get(ENV_FILE)
    if not path:
        return {}, None
    real = os.path.realpath(path)
    top = os.path.realpath(repo_top)
    if real == top or real.startswith(top + os.sep):
        raise ScanError("%s names a file inside the repository; private values "
                        "must live outside it" % ENV_FILE)
    try:
        with open(real, encoding="utf-8") as f:
            return parse_private(f.read(), ENV_FILE, False), ENV_FILE
    except UnicodeDecodeError:
        raise ScanError("%s: not UTF-8 text" % ENV_FILE)
    except OSError as e:
        raise ScanError("%s: cannot read: %s" % (ENV_FILE, e.strerror))


def load_allow(path):
    rules = []
    try:
        with open(path, encoding="utf-8") as f:
            lines = f.read().splitlines()
    except OSError as e:
        raise ScanError("allow file %s: %s" % (path, e.strerror))
    for n, raw in enumerate(lines, 1):
        if not raw.strip() or raw.lstrip().startswith("#"):
            continue
        parts = [p.strip() for p in raw.split(" | ")]
        if len(parts) != 5 or parts[0] not in ("drop", "info") or not parts[4]:
            raise ScanError("%s:%d: not `action | class | glob | regex | reason`"
                            " with action drop or info" % (path, n))
        action, cls, glob, rx, reason = parts
        if cls != "*" and cls not in ALL_CLASSES:
            raise ScanError("%s:%d: unknown class %r" % (path, n, cls))
        try:
            crx = re.compile(rx)
        except re.error as e:
            raise ScanError("%s:%d: bad regex: %s" % (path, n, e))
        rules.append((action, cls, glob, crx, reason, n))
    return rules


def allow_rule(rules, cls, path, line, start, end):
    for rule in rules:
        action, rcls, glob, crx, _, _ = rule
        if rcls not in ("*", cls) or not fnmatch.fnmatchcase(path, glob):
            continue
        for m in crx.finditer(line):
            if m.start() < end and start < m.end():
                return rule
    return None


# --- masking ----------------------------------------------------------------

def mask_word(s):
    return "%s***[%d]" % (s[:1], len(s)) if s else s


def mask(value):
    if "@" in value:
        return "@".join(mask_word(p) for p in value.split("@"))
    return mask_word(value)


def redactor(private):
    """A function that masks every private value inside a printed string.

    Any occurrence counts, in any case and inside longer words: over-masking a
    path or a line is harmless, printing a private value is not.
    """
    words = [v for vs in private.values() for v in vs]
    if not words:
        return lambda s: s
    rx = re.compile(word_alternation(words), re.I)
    return lambda s: rx.sub(lambda m: mask_word(m.group(0)), s)


class RedactingWriter:
    """A text stream that masks private values in everything written to it.

    Whole lines are masked, so a value split over two write() calls is still
    found; flush() masks and writes the rest.
    """

    def __init__(self, stream, redact):
        self.stream, self.redact, self.pending = stream, redact, ""

    def write(self, s):
        self.pending += s
        head, nl, self.pending = self.pending.rpartition("\n")
        if nl:
            self.stream.write(self.redact(head + nl))
        return len(s)

    def flush(self):
        if self.pending:
            self.stream.write(self.redact(self.pending))
            self.pending = ""
        self.stream.flush()


# --- git --------------------------------------------------------------------

def git(repo, *args, data=None):
    p = subprocess.run(["git", "-C", repo, *args], input=data,
                       capture_output=True)
    if p.returncode != 0:
        raise ScanError("git %s: %s" % (" ".join(args),
                                         p.stderr.decode(errors="replace").strip()))
    return p.stdout


def tree_blobs(repo, rev):
    """[(path, blob id)] of REV's tree, without the exclusions."""
    out = git(repo, "ls-tree", "-r", "-z", "--full-tree", rev)
    blobs = []
    for entry in out.decode("utf-8", "surrogateescape").split("\0"):
        if not entry:
            continue
        meta, path = entry.split("\t", 1)
        _, typ, oid = meta.split()
        if typ != "blob" or path.startswith(EXCLUDE_PREFIXES):
            continue
        blobs.append((path, oid))
    return blobs


def new_commits(repo, base, tip):
    """[(commit id, [parent ids])] of BASE..TIP, parents before children."""
    out = git(repo, "rev-list", "--reverse", "--topo-order", "--parents",
              "%s..%s" % (base, tip))
    return [(ids[0], ids[1:])
            for ids in (ln.split() for ln in out.decode().splitlines())]


def changed_blobs(repo, parent, commit):
    """{(path, blob id)} of COMMIT that PARENT (None: a root) does not have."""
    out = git(repo, "diff-tree", "-r", "-z", "--no-renames", "--no-commit-id",
              *([parent, commit] if parent else ["--root", commit]))
    fields = out.decode("utf-8", "surrogateescape").split("\0")
    pairs = set()
    for meta, path in zip(fields[::2], fields[1::2]):
        _, mode, old, new, status = meta.split()
        # Deleted, a submodule, a change of mode alone, or excluded.
        if (status == "D" or mode == "160000" or old == new
                or path.startswith(EXCLUDE_PREFIXES)):
            continue
        pairs.add((path, new))
    return pairs


def brought_blobs(repo, commits, base):
    """{(path, blob id): first commit that brought it} of the new COMMITS.

    A pair a commit shares with one of its parents came from there: from
    another new commit, or from one BASE reaches. Pairs of BASE's own tree
    are left out too.
    """
    had = set(tree_blobs(repo, base))
    brought = {}
    for commit, parents in commits:
        pairs = changed_blobs(repo, parents[0] if parents else None, commit)
        for parent in parents[1:]:
            pairs &= changed_blobs(repo, parent, commit)
        for pair in sorted(pairs - had):
            brought.setdefault(pair, commit)
    return brought


def blob_at(repo, rev, path):
    """The blob id of PATH in REV's tree, or None."""
    out = git(repo, "ls-tree", "--full-tree", rev, "--", path).split()
    return out[2].decode() if out else None


def changed_rules(repo, base, brought, allow_path):
    """The scanner's own files by which a blob BASE holds may now read
    otherwise: changed by a new commit, or in use and not BASE's."""
    changed = []
    for path, used in ((SCANNER_PATH, os.path.abspath(__file__)),
                       (ALLOW_PATH, os.path.abspath(allow_path))):
        oid = git(repo, "hash-object", "--path=" + path, used).decode().strip()
        if (oid != blob_at(repo, base, path)
                or any(p == path for p, _ in brought)):
            changed.append(path)
    return changed


def read_blobs(repo, oids):
    """Yield the contents of each object id, in order (one cat-file process)."""
    p = subprocess.Popen(["git", "-C", repo, "cat-file", "--batch"],
                         stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    try:
        for oid in oids:
            p.stdin.write(oid.encode() + b"\n")
            p.stdin.flush()
            header = p.stdout.readline().split()
            if len(header) != 3:
                raise ScanError("git cat-file: no object %s" % oid)
            size = int(header[2])
            data = p.stdout.read(size)
            p.stdout.read(1)
            yield data
    finally:
        p.stdin.close()
        p.wait()


# --- scan -------------------------------------------------------------------

def scan(repo, entries, rules, private):
    """{class: {"hits": [...], "info": [...], "dropped": n}} and the classes.

    ENTRIES are (path, object id, commit): a file of a tree, with the commit
    that brought it or None, or with PATH None the message of COMMIT.
    """
    classes = build_classes(private)
    rules = [("drop", "owner-login", "*", re.compile(re.escape(name)),
              "the owner's public name", 0)
             for name in private.get("public-name", [])] + list(rules)
    result = {c[0]: {"hits": [], "info": [], "dropped": 0} for c in classes}

    def scan_line(cls, path, lineno, line, commit):
        key, _, _, rx, check = cls
        for m in rx.finditer(line):
            if check and not check(m):
                continue
            grp = "v" if "v" in rx.groupindex and m.group("v") else 0
            rule = allow_rule(rules, key, path, line, *m.span())
            if rule and rule[0] == "drop":
                result[key]["dropped"] += 1
                continue
            hit = (path, lineno, m.group(grp), rule[4] if rule else None,
                   commit)
            result[key]["info" if rule else "hits"].append(hit)

    # (class, its NEEDLES or None) for the classes that run. A class's hits
    # are in path, then line, then match order; the classes keep separate
    # lists, so a file is read class by class.
    run_classes = [(c, NEEDLES.get(c[0])) for c in classes if c[3] is not None]
    for (path, _, commit), data in zip(
            entries, read_blobs(repo, [e[1] for e in entries])):
        message = path is None
        if message:
            # The text after the commit's header lines. The label is no
            # published path (a hex id can hold a port's digits).
            path, data = MESSAGE_PATH + commit[:12], data.partition(b"\n\n")[2]
            commit = None
        binary = not message and b"\0" in data[:8000]
        text = "" if binary else data.decode("utf-8", "replace")
        lines = None
        for cls, need in run_classes:
            # The path is published too (binary files included): its hits
            # are line 0, printed as `<path>:path`.
            if not message and (need is None or any(n in path for n in need)):
                scan_line(cls, path, 0, path, commit)
            if binary or need is not None and not any(n in text for n in need):
                continue
            if lines is None:
                lines = text.splitlines()
            if need is None:
                sel = enumerate(lines, 1)
            elif len(need) == 1:
                n = need[0]
                sel = [(i, l) for i, l in enumerate(lines, 1) if n in l]
            else:
                sel = [(i, l) for i, l in enumerate(lines, 1)
                       if any(n in l for n in need)]
            for lineno, line in sel:
                scan_line(cls, path, lineno, line, commit)
    return result, classes


def in_commit(commit):
    return "  in %s" % commit[:12] if commit else ""


def report(label, what, result, classes, private, source, out):
    """Print the report of LABEL, WHAT was read of it; return the exit
    status."""
    findings = not_run = infos = dropped = 0
    print("redaction-scan: %s, %s (%s excluded)"
          % (label, what, ", ".join(EXCLUDE_PREFIXES)), file=out)
    print("private values: %s" % (
        "from %s (%s)" % (source, ", ".join(
            "%s x%d" % (k, len(private[k])) for k in PRIVATE_KEYS if k in private))
        if source else "none (set %s or %s)" % (ENV_VALUES, ENV_FILE)), file=out)
    for key, title, sev, rx, _ in classes:
        r = result[key]
        dropped += r["dropped"]
        infos += len(r["info"])
        partial = key == "login-at-host" and not private
        if rx is None or partial:
            not_run += 1
        if rx is None:
            state = "not run (no private values)"
        else:
            n = len(r["hits"])
            if sev in FINDING:
                findings += n
                state = "%d finding(s)" % n if n else "ok"
            else:
                infos += n
                state = "%d informational" % n
            if partial:
                state += "; not run for the private logins (root only)"
        print("[%s] %-14s %s: %s%s" % (sev, key, title, state,
              ", %d look-alike(s) dropped" % r["dropped"] if r["dropped"] else ""),
              file=out)
        for path, lineno, value, _, commit in r["hits"]:
            print("      %s:%s  %s%s" % (path, lineno or "path", mask(value),
                                        in_commit(commit)), file=out)
        for path, lineno, value, reason, commit in r["info"]:
            print("      info %s:%s  %s  (%s)%s" % (
                path, lineno or "path", mask(value), reason,
                in_commit(commit)), file=out)
    status = (EXIT_FINDING if findings else EXIT_NOT_RUN if not_run else EXIT_OK)
    print("summary: %d H/M finding(s), %d class(es) not run, %d informational, "
          "%d look-alike(s) dropped: %s" % (
              findings, not_run, infos, dropped,
              {EXIT_OK: "clean", EXIT_FINDING: "FINDINGS",
               EXIT_NOT_RUN: "NOT COMPLETE (private classes not run)"}[status]),
          file=out)
    return status


def run(rev, allow_path, since=None, out=sys.stdout, err=sys.stderr, repo="."):
    """Scan REV's tree, or with SINCE what SINCE..REV brings; every line printed (report and errors) goes through the
    redactor of the private values, once they are read."""
    private = {}
    try:
        top = git(repo, "rev-parse", "--show-toplevel").decode().strip()
        private, source = load_private(top)
        def commit_id(name):
            return git(top, "rev-parse", "--verify", "--quiet",
                       name + "^{commit}").decode().strip()

        sha = commit_id(rev)
        rules = load_allow(allow_path)
        note = None
        if since is None:
            entries = [(p, o, None) for p, o in tree_blobs(top, sha)]
            label = "%s (%s)" % (rev, sha[:12])
            what = "%d files" % len(entries)
        else:
            base = commit_id(since)
            commits = new_commits(top, base, sha)
            brought = brought_blobs(top, commits, base)
            entries = [(p, o, c) for (p, o), c in brought.items()]
            label = "%s..%s (%s..%s)" % (since, rev, base[:12], sha[:12])
            what = "%d new commit(s), %d new file version(s)" % (
                len(commits), len(entries))
            changed = changed_rules(top, base, brought, allow_path)
            if changed:
                whole = [(p, o, None) for p, o in tree_blobs(top, sha)
                         if (p, o) not in brought]
                entries += whole
                note = "%s differs from %s's: %d more files of %s's tree" % (
                    ", ".join(changed), since, len(whole), rev)
            entries += [(None, c, c) for c, _ in commits]
        result, classes = scan(top, entries, rules, private)
    except ScanError as e:
        err = RedactingWriter(err, redactor(private))
        print("redaction-scan: %s" % e, file=err)
        err.flush()
        return EXIT_ERROR
    out = RedactingWriter(out, redactor(private))
    if note:
        print("redaction-scan: whole tree too: %s" % note, file=out)
    status = report(label, what, result, classes, private, source, out)
    out.flush()
    return status


# --- self-test --------------------------------------------------------------

def self_test():
    """Scan a throwaway repository of fixtures; 0 when every check holds.

    The fixture values are assembled at run time so that this file itself
    holds none of them (the scan reads this file too).
    """
    j = "".join
    dot = ".".join
    priv4 = dot(["10", "0", "0", "1"])
    tail4 = dot(["100", "64", "0", "7"])
    names = {"owner": j(["ownr", "fixture"]),
             "runner": j(["runner-alpha", ".example.invalid"]),
             "login": j(["labuser", "x"]),
             "public": j(["Ownr", "fixture Example"])}
    fixtures = {
        "src/a.txt": "\n".join([
            "docs: 192.0.2.1 198.51.100.2 203.0.113.3 are RFC 5737",
            "section 13.10.3.1.2 is not an address",
            "a private address " + priv4 + " here",
            "tailnet " + tail4 + ":40001",
            "link-local " + j(["fe80", "::1"]) + " and ULA " + j(["fd12", ":3456:789a::1"]),
            "home " + j(["/ho", "me/someone/x"]) + " and " + j(["/Us", "ers/other"]),
            "placeholder /home/<user> is fine",
            "board " + j(["verdin-am62p-", "1a2b3c4d"]) + " and verdin-imx8mp-00000000"
            + " and " + j(["verdin-imx95-", "5e6f7a8b"]),
            "bridge port " + j(["3593", "4"]),
            "dns " + j(["box.tail", "0000.ts", ".net"]),
            "token " + j(["gh", "p_"]) + "A" * 36,
            "key " + j(["-----BEGIN ", "RSA PRIVATE KEY-----"]),
            j(["pass", "word = "]) + "hunter2x",
            "sudoers: ALL=(ALL) " + j(["NOPASS", "WD:"]) + " ALL",
            "mail " + j(["someone", "@corp.example.com"]) + " and t@example.invalid",
            "upstream " + j(["dev", "@upstream.example.org"]),
            "layout " + j(["$HOME/com/", "github/org/repo"]),
            "owner " + names["owner"] + " and " + j([names["login"], "@lab-box"])
            + ", by " + names["public"],
            "root " + j(["root", "@realhost"]) + " vs root@<t6>",
            "runner " + names["runner"],
            "banner " + j(["Serial", "# Q7R8S9T1"]) + " and " + j(["Serial", "#: Q7R8S9T2"])
            + " and " + j(["serial", "#=Q7R8S9T3"]) + ", not " + j(["Serial", "# <serial>"])
            + " nor the " + j(["'Serial", "#' value"]) + ", fakes " + j(["Serial", "# 00000000"])
            + " " + j(["Serial", "#: FAKE0004"]),
        ]) + "\n",
        names["runner"] + ".log": "port " + j(["3593", "5"]) + " in a file named after a lab host\n",
        "logs/" + names["owner"] + "-notes.txt": "only the path names the owner\n",
        "third_party/x.txt": "excluded " + priv4 + "\n",
        "bin.dat": "binary\0" + priv4 + "\n",
    }
    with open(os.path.join(HERE, "testdata", "redaction-scan", "deqp-version.txt"),
              encoding="utf-8") as f:
        fixtures["src/deqp.txt"] = f.read().replace("@PRIVATE_IPV4@", priv4)
    allow = "\n".join([
        "# fixture allow file",
        "drop | * | * | <[A-Za-z0-9_.-]+> | placeholders",
        "drop | * | * | /home/<[^>]*> | placeholder home",
        "drop | som-serial | * | verdin-(am62p|imx8mp)-00000000 | zeroed serial",
        "drop | password | * | NOPASSWD: | sudoers rule",
        "drop | email | * | [A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\\.invalid | .invalid",
        "info | email | src/* | @upstream\\.example\\.org | upstream author",
        "",
    ])
    entries = ["owner-login: " + names["owner"],
               "public-name: " + names["public"],
               "login: " + names["login"],
               "lab-host: " + names["runner"]]
    private_text = "\n".join(["# fixture private values"] + entries + [""])
    # The same values, with what a hand-written file holds: a BOM, CRLF line
    # ends, a quoted value, a repeat, and comments with `;` and `:` in them.
    private_messy = "﻿" + "\r\n".join([
        "# fixture; private: values",
        entries[0] + "   # the owner; login: not an entry",
        "Public-Name: \"" + names["public"] + "\"",
        "  " + entries[2],
        entries[3] + " # a runner; see: elsewhere",
        entries[0],
        "",
    ])
    failures = []

    def check(desc, ok):
        print("%s  %s" % ("ok  " if ok else "FAIL", desc))
        if not ok:
            failures.append(desc)

    tmp = tempfile.mkdtemp(prefix="redaction-scan-")
    try:
        repo = os.path.join(tmp, "repo")
        os.makedirs(repo)
        env = dict(os.environ, GIT_CONFIG_NOSYSTEM="1", HOME=tmp,
                   GIT_AUTHOR_NAME="t", GIT_AUTHOR_EMAIL="t@example.invalid",
                   GIT_COMMITTER_NAME="t",
                   GIT_COMMITTER_EMAIL="t@example.invalid")
        for k in (ENV_VALUES, ENV_FILE):
            env.pop(k, None)
        for path, text in fixtures.items():
            full = os.path.join(repo, path)
            os.makedirs(os.path.dirname(full), exist_ok=True)
            with open(full, "w", encoding="utf-8", newline="\n") as f:
                f.write(text)
        for args in (["init", "-q"], ["add", "-A"], ["commit", "-q", "-m", "f"]):
            subprocess.run(["git", "-C", repo, *args], env=env, check=True,
                           capture_output=True)
        allow_path = os.path.join(tmp, "allow")
        with open(allow_path, "w", encoding="utf-8") as f:
            f.write(allow)
        priv_path = os.path.join(tmp, "private")
        with open(priv_path, "w", encoding="utf-8") as f:
            f.write(private_text)

        def scan_with(extra_env, *args):
            e = dict(env, **extra_env)
            p = subprocess.run([sys.executable, "-I", os.path.abspath(__file__),
                                "--allow", allow_path, *args],
                               cwd=repo, env=e, capture_output=True, text=True)
            return p.returncode, p.stdout, p.stderr

        def lines_of(out, key):
            """The hit lines under class KEY's header."""
            got, inside = [], False
            for line in out.splitlines():
                if line.startswith("["):
                    inside = line.split()[1] == key
                elif line.startswith("      ") and inside:
                    got.append(line.strip())
            return got

        def header(out, key):
            return next((ln for ln in out.splitlines()
                         if ln.startswith("[") and ln.split()[1] == key), "")

        rc, out, err = scan_with({})
        check("no private values: exit 1 (findings) %s" % rc, rc == EXIT_FINDING)
        for key in ("owner-login", "lab-host"):
            check("no private values: %s not run" % key,
                  "not run (no private values)" in header(out, key))
        check("no private values: login-at-host checks root only",
              "root only" in header(out, "login-at-host")
              and lines_of(out, "login-at-host") == ["src/a.txt:19  r***[4]@r***[8]"])
        check("no private values: the summary counts 3 classes not run",
              "3 class(es) not run" in out)
        expect = {
            "home-path": ["src/a.txt:6  /***[13]", "src/a.txt:6  /***[12]"],
            "private-ipv4": ["src/a.txt:3  1***[8]", "src/a.txt:4  1***[10]",
                             "src/deqp.txt:7  1***[8]"],
            "ipv6-local": ["src/a.txt:5  f***[7]", "src/a.txt:5  f***[17]"],
            "som-serial": ["src/a.txt:8  v***[21]", "src/a.txt:8  v***[21]"],
            "usb-serial": ["src/a.txt:21  Q***[8]", "src/a.txt:21  Q***[8]",
                           "src/a.txt:21  Q***[8]"],
            "bridge-port": [names["runner"] + ".log:1  3***[5]",
                            "src/a.txt:9  3***[5]"],
            "tailnet-dns": ["src/a.txt:10  b***[19]"],
            "token": ["src/a.txt:11  g***[40]", "src/a.txt:12  -***[26]"],
            "password": ["src/a.txt:13  h***[8]"],
            "email": ["src/a.txt:15  s***[7]@c***[16]",
                      "info src/a.txt:16  d***[3]@u***[20]  (upstream author)"],
            "lab-layout": ["src/a.txt:17  $***[20]"],
        }
        for key, want in expect.items():
            got = lines_of(out, key)
            check("%s: hits %s" % (key, want), got == want)
        check("drop rules: 3 look-alikes dropped (zeroed serial, NOPASSWD, "
              ".invalid)", "3 look-alike(s) dropped:" in out)
        check("RFC 5737 and section numbers are not private IPv4",
              len([ln for ln in lines_of(out, "private-ipv4")
                   if ln.startswith("src/a.txt:")]) == 2)
        check("a dEQP release (after vulkan-cts-, before -<n>-g<hex>) is not "
              "an address, the real one beside it is",
              [ln for ln in lines_of(out, "private-ipv4")
               if ln.startswith("src/deqp.txt:")] == ["src/deqp.txt:7  1***[8]"])
        check("third_party/ and binary files are excluded",
              not any(("third_party/" in ln
                       or "bin.dat" in ln) for ln in out.splitlines()
                      if ln.startswith("      ")))
        clear = [priv4, tail4, "someone", "hunter2x", "corp.example", "1a2b3c4d"]
        check("nothing is printed in clear",
              not any(v in out + err for v in clear))

        rc, out, err = scan_with({ENV_FILE: priv_path})
        check("private file: exit 1 (findings) %s" % rc, rc == EXIT_FINDING)
        check("private file: no class not run", "0 class(es) not run" in out)
        check("owner-login hits in the text and in a path, masked",
              lines_of(out, "owner-login") == [
                  "logs/o***[11]-notes.txt:path  o***[11]",
                  "src/a.txt:18  o***[11]"])
        check("login-at-host hits root and the private login",
              lines_of(out, "login-at-host") == [
                  "src/a.txt:18  l***[8]@l***[7]", "src/a.txt:19  r***[4]@r***[8]"])
        check("lab-host hits as a whole word and in a file name, masked",
              lines_of(out, "lab-host") == ["r***[28].log:path  r***[28]",
                                            "src/a.txt:20  r***[28]"]
              and lines_of(out, "bridge-port")[0] == "r***[28].log:1  3***[5]")
        check("private values never printed",
              not any(v.lower() in (out + err).lower() for v in names.values()))
        check("the header counts entries, never values",
              "owner-login x1, public-name x1, login x1, lab-host x1" in out)
        check("owner-login inside the public name is a look-alike",
              "1 look-alike(s) dropped" in header(out, "owner-login"))
        body = [ln for ln in out.splitlines() if ln.startswith(("[", " "))]

        def same_values(rc2, out2):
            return rc2 == rc and body == [
                ln for ln in out2.splitlines() if ln.startswith(("[", " "))]

        rc2, out2, _ = scan_with({ENV_VALUES: ";".join(entries) +
                                  " # a comment; with: semicolons"})
        check("the variable reads the same values (`;` entries, a comment "
              "with `;` and `:`)", same_values(rc2, out2))
        with open(priv_path, "w", encoding="utf-8", newline="") as f:
            f.write(private_messy)
        rc2, out2, err2 = scan_with({ENV_FILE: priv_path})
        check("a file with a BOM, CRLF, quotes, repeats and comments holding "
              "`;` and `:` reads the same values %s" % err2.strip(),
              same_values(rc2, out2))
        rc2, _, err2 = scan_with({ENV_FILE: priv_path}, names["owner"] + "-rev")
        check("an error message masks the private values (exit 2)",
              rc2 == EXIT_ERROR and "o***[11]-rev" in err2
              and names["owner"] not in err2)
        with open(priv_path, "w", encoding="utf-8") as f:
            f.write(private_text)

        inside = os.path.join(repo, "priv.txt")
        with open(inside, "w", encoding="utf-8") as f:
            f.write(private_text)
        rc, _, err = scan_with({ENV_FILE: inside})
        check("a private file inside the repository is refused (exit 2)",
              rc == EXIT_ERROR and "outside" in err)
        rc, _, err = scan_with({ENV_VALUES: "owner: " + names["owner"]})
        check("a bad private entry is refused without echoing it",
              rc == EXIT_ERROR and names["owner"] not in err)
        bad_path = os.path.join(tmp, "bad")
        with open(bad_path, "w", encoding="utf-8") as f:
            f.write("# ok\n" + entries[0] + "\nlab-host:\n")
        rc, _, err = scan_with({ENV_FILE: bad_path})
        check("an entry without a value is refused with its line number",
              rc == EXIT_ERROR and "line 3:" in err)
        rc, _, _ = scan_with({}, "no-such-rev")
        check("an unknown revision exits 2", rc == EXIT_ERROR)

        # A clean tree: exit 3 without private values, 0 with them.
        clean = os.path.join(tmp, "clean")
        os.makedirs(clean)
        with open(os.path.join(clean, "ok.txt"), "w", encoding="utf-8") as f:
            f.write("nothing private: 192.0.2.10, root@<board>\n")
        for args in (["init", "-q"], ["add", "-A"], ["commit", "-q", "-m", "c"]):
            subprocess.run(["git", "-C", clean, *args], env=env, check=True,
                           capture_output=True)
        e = dict(env)
        p = subprocess.run([sys.executable, "-I", os.path.abspath(__file__),
                            "--allow", allow_path, "HEAD"], cwd=clean, env=e,
                           capture_output=True, text=True)
        check("clean tree, no private values: exit 3 %s" % p.returncode,
              p.returncode == EXIT_NOT_RUN)
        e[ENV_FILE] = priv_path
        p = subprocess.run([sys.executable, "-I", os.path.abspath(__file__),
                            "--allow", allow_path, "HEAD"], cwd=clean, env=e,
                           capture_output=True, text=True)
        check("clean tree, private values: exit 0 %s" % p.returncode,
              p.returncode == EXIT_OK and "summary: 0 H/M" in p.stdout)

        self_test_since(tmp, env, priv4, names["owner"], priv_path, check)

        try:
            repo_rules = load_allow(REPO_ALLOW)
            check("tools/release/redaction-scan.allow parses", True)
        except ScanError as ex:
            repo_rules = []
            check("tools/release/redaction-scan.allow parses: %s" % ex, False)

        # The tree's allow file on look-alikes of its own rules: every hit
        # in DROP is dropped, none in KEEP is.
        tool = j(["tool", "x"])
        # The lab names of the rules below, and a near miss of each (the same
        # word with one more letter), as private values; and a login `user`.
        lab = [tool, "armadillo.local", "armadillo.localx", "yakogl-gate",
               "yakogl-gate2", "ccfarm", "ccfarm2", "lab7"]
        rxs = {c[0]: c[3] for c in build_classes({"lab-host": lab,
                                                  "login": ["user"]})}

        def outcome(key, path, line):
            """[True for a dropped hit, False for a kept one] of LINE."""
            return [(allow_rule(repo_rules, key, path, line, *m.span())
                     or "x")[0] == "drop" for m in rxs[key].finditer(line)]

        def dropped(key, path, line):
            got = outcome(key, path, line)
            return bool(got) and all(got)

        def kept(key, path, line):
            return False in outcome(key, path, line)

        env_drop = ["`%s image build` with %s_RECIPES=tools/env" % (tool, tool.upper()),
                    "an %s session (`%s login`; %s_URL names" % (tool, tool, tool.upper()),
                    "command -v %s >/dev/null || echo no %s CLI" % (tool, tool),
                    "The %s pool, `%s pool apply` (%s-complex docs)" % (tool, tool, tool)]
        for line in env_drop:
            check("allow: tools/env look-alike dropped: %s" % line,
                  dropped("lab-host", "tools/env/x.sh", line))
        for path, line in (("tools/env/x.sh", "ssh to %s first" % tool),
                           ("tools/y.sh", "`%s image build`" % tool)):
            check("allow: %s in %s stays a finding" % (line, path),
                  kept("lab-host", path, line))
        check("allow: a regex named SECRET is a look-alike",
              dropped("password", "tools/x.py",
                      j(["SEC", "RET = re.compile("]) + "r\"/home/\")"))
        check("allow: a secret value in Python stays a finding",
              kept("password", "tools/x.py", j(["SEC", "RET = \"abcdef\""])))
        # The narrow rules for fixtures of held files: the value in its path
        # is dropped; the same value elsewhere and another value in the same
        # path stay findings.  Every value is assembled from parts.
        other = "tools/y.sh"
        board = "tools/board/selftest/verdict_selftest.sh"
        readme = "tools/cts/mali-slice-readme-selftest.sh"
        triage = "tools/cts/mali-fail-triage.py"
        c_txt = ("tools/cts/testdata/mali-fail-triage/slices/"
                 "2026-11-09-t6-gles2-S1-11111111/kmsg/c.txt")
        redact = "tools/cts/mali-slice-redact.py"
        mp2 = "tools/mp2_uboot_record_check.py"
        fixtures = [
            ("email", board, ["tester", "@pi5-fake.example"],
             ["tester", "@pi5-other.example"]),
            ("private-ipv4", board, ["100.64", ".7.9"], ["100.64", ".7.10"]),
            ("private-ipv4", board, ["10.20", ".30.40"], ["10.20", ".30.41"]),
            ("login-at-host", board, ["root", "@t6fake-host"], ["root", "@t6fake-other"]),
            ("login-at-host", board, ["root", "@t6fake-host"], ["root", "@t6fake-hostx"]),
            ("private-ipv4", readme, ["10.1", ".2.3"], ["10.1", ".2.30"]),
            ("login-at-host", readme, ["root", "@board"], ["root", "@board2"]),
            ("email", "tools/cts/x2-glmark2-scenes-selftest.sh",
             ["t", "@example.com"], ["t", "@example.net"]),
            ("home-path", "tools/cts/mali-glmark2-selftest.sh",
             ["/ho", "me/yakogl-mali-glmark2"], ["/ho", "me/yakogl-other"]),
            ("home-path", "tools/cts/mali-glmark2-session-selftest.sh",
             ["/ho", "me/yakogl-mali-glmark2"], ["/ho", "me/yakogl-other"]),
            ("private-ipv4", triage, ["10.1", ".2.3"], ["10.1", ".2.30"]),
            ("login-at-host", triage, ["root", "@nano"], ["root", "@nano2"]),
            ("private-ipv4", c_txt, ["10.9", ".8.7"], ["10.9", ".8.70"]),
            ("login-at-host", c_txt, ["root", "@board"], ["root", "@board2"]),
            ("login-at-host", "tools/cts/testdata/mali-slice-redact/dirty/kmsg/a.txt",
             ["root", "@board"], ["root", "@board2"]),
            ("tailnet-dns", "tools/cts/testdata/mali-slice-redact/dirty/meta.txt",
             ["board-1", ".example.ts", ".net"], ["board-2", ".example.ts", ".net"]),
            ("private-ipv4", redact, ["100.64", ".0.0"], ["100.64", ".0.1"]),
            ("private-ipv4", redact, ["100.64", ".0.9"], ["100.64", ".0.1"]),
            ("ipv6-local", redact, ["fe80", "::1"], ["fe80", "::2"]),
            ("login-at-host", redact, ["root", "@board"], ["root", "@board2"]),
            ("login-at-host", redact, ["root", "@192.0", ".2.7"],
             ["root", "@192.0", ".2.8"]),
            ("tailnet-dns", redact, ["board-1", ".example.ts", ".net"],
             ["board-2", ".example.ts", ".net"]),
            ("email", redact, ["serial-getty", "@ttyS2.service"],
             ["serial-getty", "@ttyS3.service"]),
            ("private-ipv4", mp2, ["10.1", ".2.3"], ["10.1", ".2.30"]),
            ("private-ipv4", mp2, ["10.9", ".8.7"], ["10.9", ".8.70"]),
            ("ipv6-local", mp2, ["fe80:", ":1ff:fe23:4567:890a"],
             ["fe80:", ":1ff:fe23:4567:890b"]),
            ("tailnet-dns", mp2, ["dk1", ".tail1234.ts", ".net"],
             ["dk2", ".tail1234.ts", ".net"]),
        ]
        for key, path, val, near in fixtures:
            line = "fixture %s end" % j(val)
            check("allow: %s %s in %s is dropped" % (key, path, "its path"),
                  dropped(key, path, line))
            check("allow: %s %s elsewhere stays a finding" % (key, path),
                  kept(key, other, line))
            check("allow: another %s in %s stays a finding" % (key, path),
                  kept(key, path, "fixture %s end" % j(near)))
        # The tree's other rules, each with a fixture it drops (or lists, for
        # `info`) and a near miss at the same path that stays a finding.  A
        # rule with a path glob also keeps the fixture elsewhere.  The
        # etnaviv header rule matches any address in its path: its near
        # miss is the same address in a file that is no `.xml.h`.
        def actions(key, path, line):
            return [(allow_rule(repo_rules, key, path, line, *m.span())
                     or ("none",))[0] for m in rxs[key].finditer(line)]

        def acted(key, path, line, action):
            got = actions(key, path, line)
            return bool(got) and all(a == action for a in got)

        def left(key, path, line):
            return "none" in actions(key, path, line)

        pst = "tools/cts/pr-session-selftest.sh"
        pre = "tools/cts/imx8mp-gles3-preflight-selftest.sh"
        lock = "tools/mali/panthor/tests/board_lock.rs"
        scanner = "tools/release/redaction-scan.py"
        xml_h = "driver/src/vivante/hw/state.xml.h"
        regs = "driver/rust/src/soc/imx8mp/regs.rs"
        pad = "tools/y.sh"
        rules = [
            ("home-path", pad, "drop", ["/ho", "me/..."], ["/ho", "me/.cache"]),
            ("login-at-host", pad, "drop", ["root", "@BOARD"], ["root", "@BOARD2"]),
            ("login-at-host", pad, "drop", ["root", "@localhost"],
             ["root", "@localhost2"]),
            ("login-at-host", lock, "drop", ["root", "@board-lock-test"],
             ["root", "@board-lock-other"]),
            ("login-at-host", pad, "drop", ["<user", "@host>"], ["<user", "@hostx>"]),
            ("private-ipv4", pst, "drop", ["secret-user", "@10.9", ".8.7"],
             ["secret-user", "@10.9", ".8.70"]),
            ("password", pre, "drop", ["SEC", "RET=ttyUSB9"], ["SEC", "RET=ttyACM0"]),
            ("som-serial", pad, "drop", ["verdin-am62p-", "00000000"],
             ["verdin-am62p-", "0000000a"]),
            ("password", pad, "drop", ["NOPASS", "WD: ALL"], ["PASS", "WD: ALL"]),
            ("lab-host", pad, "drop", ["armadillo", ".local"],
             ["armadillo", ".localx"]),
            ("lab-host", pad, "drop", ["yakogl", "-gate"], ["yakogl", "-gate2"]),
            ("lab-host", pad, "drop", ["cc", "farm"], ["cc", "farm2"]),
            # A fake lab host `lab7` as the PHY prefix of a register name,
            # as a field and in a field's doc line; the bare name stays.
            ("lab-host", regs, "drop", ["pub const A53_LAB7", "_PHY_PDN_STATUS_MASK"],
             ["pub const LAB7", ": u32"]),
            ("lab-host", regs, "drop", ["/// 0b1..Map LAB7", "_PHY to A53 domain"],
             ["ssh lab7", " first"]),
            ("lab-layout", scanner, "drop", ["$HOME", "/com/github/org"],
             ["~", "/com/github/org"]),
            ("email", pad, "drop", ["someone", "@host.invalid"],
             ["someone", "@host.invalidx"]),
            ("email", pad, "drop", ["t", "@example.org"], ["t", "@example.net"]),
            ("email", pad, "drop", ["git", "@github.com"], ["git", "@gitlab.com"]),
            ("email", "commit-message/0123456789ab", "drop",
             ["noreply", "@anthropic.com"], ["noreply", "@anthropic.org"]),
            ("email", pad, "drop", ["mmc", "@fa10000.bootdev.part_1"],
             ["mmc", "@fa10000.bootdevice.part_1"]),
            ("email", "tools/testdata/c.txt", "drop", ["user", "@1000.service"],
             ["user", "@1001.service"]),
            ("email", "docs/notes/pre-study-iq9075.md", "drop",
             ["<abc", "@oss.qualcomm.com>"], ["<abc", "@qti.qualcomm.com>"]),
            ("email", pad, "info", ["info", "@slint.dev"], ["help", "@slint.dev"]),
            ("email", pad, "info", ["dev", "@kdab.com"], ["dev", "@kdab.de"]),
            ("email", xml_h, "info", ["dev", "@example.org"], None),
            ("email", "driver/src/v3d/x.c", "info", ["robclark", "@freedesktop.org"],
             ["other", "@freedesktop.org"]),
            ("email", "tools/vivante/a.patch", "info", ["dev", "@gmail.com"],
             ["dev", "@gmail.net"]),
        ]
        for key, path, action, val, near in rules:
            line = "fixture %s end" % j(val)
            check("allow: %s %s in %s is %s" % (key, action, path, action),
                  acted(key, path, line, action))
            if near:
                check("allow: another %s in %s stays a finding" % (key, path),
                      left(key, path, "fixture %s end" % j(near)))
            if path != pad and path != scanner:
                check("allow: %s %s elsewhere stays a finding" % (key, path),
                      left(key, pad, line))
        check("allow: the etnaviv header rule is limited to .xml.h files",
              left("email", "driver/src/vivante/hw/state.h", "dev" + "@example.org"))
        # The V3D frame counter in a slice's console: dropped in the forms
        # the driver prints; the same number in any other place stays a
        # finding.
        num = j(["3593", "5"])
        console = "tools/cts/log/2000-01-01-pi4-glmark2-0/GM1.console.txt"
        counters = ["%s at frame %s%s x" % (what, num, sep) for what, sep in (
            ("job arenas high-water", ":"),
            ("binner tile pool high-water", ":"),
            ("sampler variants high-water", ":"),
            ("TFU mipmap", ":"),
            ("tiled copies for draws", ","),
            ("other copies", ":"))]
        for line in counters:
            for prefix in ("", "[00:00:01.000,000] ",
                           "[00:00:01.000,000] [refract] <default>:"):
                full = prefix + "yakogl/v3d: " + line
                check("allow: frame counter dropped: %s" % full.replace(num, "N"),
                      dropped("bridge-port", console, full))
        counter = "yakogl/v3d: " + counters[0]
        for line in ("ssh somehost:%s" % num,
                     "connect 192.0.2.1:%s failed" % num,
                     "port %s" % num,
                     "at frame %s: x" % num,
                     "yakogl/v3d: listening at somehost:%s, x" % num,
                     "yakogl/v3d: TFU mipmap at frame 1: port %s" % num):
            check("allow: %s in a slice's console stays a finding"
                  % line.replace(num, "N"),
                  outcome("bridge-port", console, line) == [False])
        check("allow: a port beside a frame counter stays a finding",
              outcome("bridge-port", console,
                      counter + " somehost:" + num) == [True, False])
        for path in ("tools/cts/log/2000-01-01-pi4-glmark2-0/README.md",
                     "docs/notes/x.console.txt", other):
            check("allow: a frame counter line in %s stays a finding" % path,
                  kept("bridge-port", path, counter))
        # The glmark2 image's measured values in a recorded console: dropped
        # in a whole series or kick line only; a port in any other line of the
        # same console stays a finding.
        console = "tools/cts/log/2000-01-01-mp2-glmark2-0/console-boot1.txt"
        name = "[refract] <default>"
        series = "glmark2-series: %s: @184: " % name
        kick = ("glmark2-kick: %s: f=1 n=0 id=5 to=0xb11d6c40/800x600"
                " targets=2 draws=1 clears=2 verts=208998 slot=0"
                " cmd=0xb014b000+2032 arena=0xb01cb000+0 ring=246"
                " vs=0xb0df6300/11 fs=0xb0df63c0/1 " % name)
        tail = ("sub=%s ret=%s busy=1 cyc=5702104 idle=50 rd=6926792"
                " wr=8295136 mc=0 sh=0 tx=0 ra=%s")
        for what, line, count in (
                ("a frame time, each column", series + "%s/31695/36115"
                 " 33322/%s/35956 33353/20157/%s" % (num, num, num), 3),
                ("kick times and a count", kick + tail % (num, num, num), 3),
                ("a kick's time beside its address set", kick + "ad=12 "
                 + tail % (num, 2, 3), 1),
                ("a kick's GPU address", "glmark2-kick: %s: ad=3"
                 " vb=2:0xa%sc0,0xb0df6300 ib=0x00000000 vt=0 ft=1:0xa%sc0"
                 " zs=0xb11d6c40" % (name, num, num), 2),
                ("a shared kick's count",
                 kick + tail % (1, 2, num) + " shared=2", 1)):
            check("allow: %s in a slice's console is dropped" % what,
                  outcome("bridge-port", console, line) == [True] * count)
        frames = series + "33322/25441/%s 33327/27956/35836" % num
        for line in ("ssh somehost:%s" % num,
                     "http://somehost.invalid:%s/x" % num,
                     "connect 192.0.2.1:%s failed" % num,
                     "port %s" % num,
                     "ra=%s" % num,
                     "x: @0: 1/2/%s" % num,
                     "port %s: @0: 1/2/3" % num,
                     "glmark2-series: %s: @0: port %s" % (name, num),
                     "glmark2-series: somehost:%s: @0: 1/2/3" % num,
                     "glmark2-kick: %s: port %s" % (name, num),
                     "glmark2-kick: somehost:%s" % num):
            check("allow: %s beside glmark2 lines stays a finding"
                  % line.replace(num, "N"),
                  outcome("bridge-port", console, line) == [False])
        for what, line in (("series", frames + " somehost:" + num),
                           ("set", "glmark2-kick: %s: ad=3 vb=0 ib=0x00000000"
                            " vt=0 ft=1:0xa%sc0 zs=0xb11d6c40 somehost:%s"
                            % (name, num, num)),
                           ("kick", kick + tail % (1, num, 3)
                            + " somehost:" + num)):
            check("allow: a %s line joined with a port stays a finding" % what,
                  outcome("bridge-port", console, line) == [False, False])
        check("allow: a series line outside tools/cts/log/ stays a finding",
              kept("bridge-port", other, frames))
        check("a comparison (`==`) is no password value",
              not rxs["password"].search("CHECK(bad_" + j(["pass", "word == 0"])
                                          + " && PM_" + j(["PASS", "WORD == 0x5a"])
                                          + ")"))
    finally:
        shutil.rmtree(tmp, ignore_errors=True)
    print("%d check(s) failed" % len(failures) if failures else "self-test passed")
    return 1 if failures else 0


def self_test_since(tmp, env, priv4, owner, priv_path, check):
    """--since over a repository that holds the scanner and an allow file."""
    repo = os.path.join(tmp, "since")
    allow_path = os.path.join(repo, ALLOW_PATH)
    address = "at " + priv4 + "\n"
    hit = "1***[8]"

    def g(*args):
        return subprocess.run(["git", "-C", repo, *args], env=env, check=True,
                              capture_output=True, text=True).stdout.strip()

    def write(path, text, mode="w"):
        full = os.path.join(repo, path)
        os.makedirs(os.path.dirname(full), exist_ok=True)
        with open(full, mode, encoding="utf-8", newline="\n") as f:
            f.write(text)

    def commit(message="c"):
        g("add", "-A")
        g("commit", "-q", "--allow-empty", "-m", message)
        return g("rev-parse", "HEAD")[:12]

    def branch(name, start="base"):
        g("checkout", "-q", "-B", name, start)

    def since(*args, extra_env=None, script=None):
        p = subprocess.run(
            [sys.executable, "-I", script or os.path.join(repo, SCANNER_PATH),
             "--since", "base", *args], cwd=repo,
            env=dict(env, **(extra_env or {})), capture_output=True, text=True)
        hits = [ln.strip() for ln in p.stdout.splitlines()
                if ln.startswith("      ")]
        return p.returncode, hits, p.stdout + p.stderr

    os.makedirs(repo)
    g("init", "-q")
    for path, source in ((SCANNER_PATH, os.path.abspath(__file__)),
                         (ALLOW_PATH, REPO_ALLOW)):
        with open(source, encoding="utf-8") as f:
            write(path, f.read())
    # Left already: a finding in BASE's tree, which a tree scan reports.
    write("old.txt", address)
    write("kept.txt", "nothing\n")
    commit()
    g("tag", "base")

    branch("clean")
    for i in range(6):
        write("n%d.txt" % i, "nothing %d\n" % i)
        commit()
    rc, hits, out = since()
    check("--since: six small commits read six file versions, not the tree",
          rc == EXIT_NOT_RUN and not hits
          and "6 new commit(s), 6 new file version(s)" in out
          and "whole tree" not in out)

    branch("removed")
    write("a.txt", address)
    first = commit()
    os.remove(os.path.join(repo, "a.txt"))
    commit()
    rc, hits, out = since()
    check("--since: a finding a later commit removes is reported, with its "
          "commit", rc == EXIT_FINDING
          and hits == ["a.txt:1  %s  in %s" % (hit, first)])

    branch("twice")
    write("a.txt", address)
    first = commit()
    write("b.txt", "x\n")
    commit()
    os.remove(os.path.join(repo, "a.txt"))
    commit()
    write("a.txt", address)
    commit()
    rc, hits, out = since()
    check("--since: a file version several commits hold is read once",
          hits == ["a.txt:1  %s  in %s" % (hit, first)]
          and "2 new file version(s)" in out)

    branch("moved")
    g("mv", "old.txt", "new.txt")
    first = commit()
    rc, hits, out = since()
    check("--since: a blob of BASE at a new path is read there",
          hits == ["new.txt:1  %s  in %s" % (hit, first)])

    branch("named")
    write(priv4 + ".log", "nothing\n")
    first = commit()
    rc, hits, out = since()
    check("--since: a new path is scanned", rc == EXIT_FINDING
          and hits == ["%s.log:path  %s  in %s" % (priv4, hit, first)])

    branch("message")
    first = commit("subject\n\nboard " + priv4)
    second = commit("by " + owner)
    rc, hits, out = since(extra_env={ENV_FILE: priv_path})
    check("--since: the messages are scanned, masked", rc == EXIT_FINDING
          and hits == ["commit-message/%s:3  %s" % (first, hit),
                       "commit-message/%s:1  o***[11]" % second]
          and priv4 not in out and owner not in out)

    branch("side")
    write("s.txt", "nothing\n")
    commit()
    branch("merged")
    write("m.txt", "nothing\n")
    commit()
    g("merge", "-q", "--no-ff", "--no-commit", "side")
    write("kept.txt", address)
    merge = commit("merge")
    rc, hits, out = since()
    check("--since: what a merge itself adds is read",
          hits == ["kept.txt:1  %s  in %s" % (hit, merge)]
          and "3 new commit(s), 3 new file version(s)" in out)

    # A branch behind BASE: what it shares with its parents has left.
    branch("main2")
    os.remove(os.path.join(repo, "old.txt"))
    commit()
    branch("behind")
    write("c.txt", "nothing\n")
    commit()
    p = subprocess.run([sys.executable, "-I",
                        os.path.join(repo, SCANNER_PATH), "--since", "main2"],
                       cwd=repo, env=env, capture_output=True, text=True)
    check("--since: a branch behind BASE does not read what BASE has dropped",
          p.returncode == EXIT_NOT_RUN and "1 new file version(s)" in p.stdout)

    for path, label in ((ALLOW_PATH, "allow file"), (SCANNER_PATH, "scanner")):
        branch("rules")
        write(path, "# changed\n", "a")
        commit()
        rc, hits, out = since()
        check("--since: a changed %s scans the whole tree" % label,
              rc == EXIT_FINDING and "whole tree too: " + path in out
              and hits == ["old.txt:1  " + hit])
        # Changed and changed back within the branch.
        g("checkout", "-q", "base", "--", path)
        commit()
        rc, hits, out = since()
        check("--since: so does the %s, changed and restored" % label,
              hits == ["old.txt:1  " + hit])

    branch("clean2")
    write("d.txt", "nothing\n")
    commit()
    write(ALLOW_PATH, "# not committed\n", "a")
    rc, hits, out = since()
    check("--since: an allow file in use that is not BASE's scans the whole "
          "tree", hits == ["old.txt:1  " + hit])
    g("checkout", "-q", "--", ALLOW_PATH)
    rc, hits, out = since("--allow", os.devnull)
    check("--since: so does another allow file",
          "whole tree too: " + ALLOW_PATH in out)
    rc, hits, out = since(script=os.path.abspath(__file__))
    check("--since: a run of the scanner that is BASE's, from elsewhere, "
          "reads the new commits only",
          "whole tree too: " + SCANNER_PATH not in out)
    p = subprocess.run(
        [sys.executable, "-I", os.path.join(repo, SCANNER_PATH), "--since",
         "no-such-base"], cwd=repo, env=env, capture_output=True)
    check("--since: an unknown base exits 2", p.returncode == EXIT_ERROR)


def main():
    ap = argparse.ArgumentParser(
        description=__doc__.split("\n\n", 1)[0],
        epilog=__doc__.split("\n\n", 1)[1],
        formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("rev", nargs="?", default="HEAD",
                    help="revision scanned (default HEAD)")
    ap.add_argument("--since", metavar="BASE",
                    help="scan only what the commits BASE..REV bring, and "
                         "their messages (before a push: origin/main)")
    ap.add_argument("--allow", default=REPO_ALLOW,
                    help="allow file (default: redaction-scan.allow next to "
                         "this script)")
    ap.add_argument("--self-test", action="store_true",
                    help="scan a throwaway fixture repository and check the "
                         "classes, masking, allow rules and exit codes")
    try:
        args = ap.parse_args()
    except SystemExit as e:
        return EXIT_ERROR if e.code else EXIT_OK
    if args.self_test:
        return self_test()
    return run(args.rev, args.allow, args.since)


if __name__ == "__main__":
    sys.exit(main())
