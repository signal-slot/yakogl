#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""Redaction check of a plan's diff (plan #388, c7).

    tools/cts/check-redaction.py [RANGE]          (default origin/main...HEAD)
    tools/cts/check-redaction.py --files F...     (every line of the files)
    tools/cts/check-redaction.py PATH...          (every line of each existing
                                                   regular file, and of every
                                                   regular file under each
                                                   existing directory, sorted,
                                                   symlinks not followed in a
                                                   directory; files and
                                                   directories may be mixed)

An argument that is neither an existing file nor a directory is a git RANGE.

It is tools/redact-diff-scan.py (imported, not copied: IPv4 outside the
documentation ranges, tailnet 100.64/10 and *.ts.net, /dev/tty* and
/dev/serial paths, MAC addresses, password/token literals, private-key
headers, the `redact-scan: ok` marker, the RANGE rules, the exit codes)
plus the classes that scanner lacks:

    ipv6         an IPv6 address (three or more colons, or a link-local prefix)
                 other than ::, ::1 and 2001:db8::/32
    usb-serial   a USB serial string: ID_SERIAL / ID_SERIAL_SHORT /
                 ATTRS{serial} / iSerial / SerialNumber with a literal value,
                 or a usb-<vendor>_<product>_<serial>-ifNN link name
    ssh-host     ssh/scp/sftp/rsync user@<host> where host is a literal name
                 or address. Placeholders pass: $VAR, ${VAR}, $(cmd), <name>,
                 example.invalid, localhost, the documentation ranges, the
                 words board and host, and github.com (the public remote).
                 Board variables in the repo: BOARD_HOST, BOARD_UART,
                 PI4_HOST, PI4_UART, PI5_HOST, PI5_UART, T6_UART,
                 RETERMINAL_HOST, RETERMINAL_UART, RETERMINAL_CONSOLE_LOG,
                 RETERMINAL_END_RE, RETERMINAL_HDMI_TIMINGS (written as
                 $NAME or ${NAME}, which pass like any other variable).
                 A placeholder user does not hide a literal host: the
                 user may be $VAR, ${VAR}, $(cmd) or <name>, the host is
                 still checked. The -l USER HOST form of ssh is read the
                 same way as USER at HOST.
    pi-serial    a Raspberry Pi board serial number: /proc/cpuinfo
                 `Serial : <16 hex>`, the `vcgencmd otp_dump` serial rows
                 (28: and 29: with 8 hex digits), and serialno=<value> or
                 serial=0x<hex> on a kernel command line. Placeholders
                 ($VAR, <serial>) and all-zero values pass.

Each line is scanned twice: as written, and as the shell reads it once
quoting is gone (shell_words below), so a value split or wrapped by quotes
is seen whole: root''@''name, "root"@"name", ro"ot"@'name', $'name',
s''sh, 10"."0... and an escaped root\\@name all become the plain word.

Output `path:line: class: masked`, exit 0 clean, 1 hits, 2 unreadable.
tools/cts/check-redaction-selftest.sh checks it.
"""
import importlib.util
import ipaddress
import os
import re
import sys

_HERE = os.path.dirname(os.path.abspath(__file__))
_spec = importlib.util.spec_from_file_location(
    "redact_diff_scan", os.path.join(_HERE, "..", "redact-diff-scan.py"))
base = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(base)

RE_V6 = re.compile(r"(?<![\w:.])(?:[0-9A-Fa-f]{0,4}:){2,7}[0-9A-Fa-f]{0,4}(?![\w:.])")
RE_USB = re.compile(
    r"(?:ID_SERIAL(?:_SHORT)?\s*=|ATTRS\{serial\}\s*==?|iSerial\s+\d+|"
    r"SerialNumber\s*[=:])\s*[\"']?([^\s\"'$<{*][^\s\"']{5,})", re.I)
RE_USBLINK = re.compile(r"\busb-[A-Za-z0-9]+_[A-Za-z0-9_.-]+-if\d{2}\b")
RE_SSHCMD = re.compile(r"\b(?:ssh|scp|sftp|rsync)\b")
# A host token ends at whitespace, a quote, a backslash (a printf `%s@host\n`
# or a shell line continuation), or shell punctuation. Without the backslash
# the host of a format string reads as `192.0.2.9\n`, past the placeholder
# check, which is a false positive on the tool's own selftest.
RE_USERHOST = re.compile(
    r"(?<![\w.$-])(\$\{\w+\}|\$\(\w+\)|\$\w+|<[\w-]+>|[A-Za-z_][\w-]*)"
    r"@([^\s'\"\\`;|&)>]+)")
# ssh -l USER [options] HOST: the login given as an option, not as user@.
RE_SSH_L = re.compile(
    r"\bssh\s+(?:-[bcDEeFIiJmOopQRSWw]\s*\S+\s+|-\w+\s+)*?-l\s*\S+\s+"
    r"(?:-[bcDEeFIiJLmOopQRSWw]\s*\S+\s+|-\w+\s+)*"
    r"([^\s'\"\\`;|&)>-][^\s'\"\\`;|&)>]*)")
# Raspberry Pi board serial (cpuinfo, otp_dump rows 28/29, kernel command line).
RE_PISER = re.compile(
    r"(?:\bSerial\s*:\s*|^\s*(?:28|29):|\bserialno=|\bserial=0x)"
    r"([0-9A-Fa-f]{8,16})(?![\w])")
PLACEHOLDER_HOSTS = {"board", "host", "localhost", "github.com"}


def v6_ok(text):
    if text.count(":") < 3 and not text.lower().startswith("fe80::"):  # redact-scan: ok
        return False
    try:
        a = ipaddress.IPv6Address(text)
    except ValueError:
        return False
    return not (a.is_unspecified or a.is_loopback
                or a in ipaddress.ip_network("2001:db8::/32"))


def host_is_placeholder(h):
    h = h.rstrip(".,:")
    if h[:1] in "$<{[%" or h.endswith(".invalid") or h in PLACEHOLDER_HOSTS:
        return True
    return base.ipv4_class(h) is None and re.fullmatch(r"[\d.]+", h) is not None


def extra_hits(line):
    hits = []
    for m in RE_V6.finditer(line):
        if v6_ok(m.group(0)):
            hits.append((m.start(), "ipv6", m.group(0)))
    for m in RE_USB.finditer(line):
        hits.append((m.start(1), "usb-serial", m.group(1)))
    for m in RE_USBLINK.finditer(line):
        hits.append((m.start(), "usb-serial", m.group(0)))
    for m in RE_PISER.finditer(line):
        if m.group(1).strip("0"):
            hits.append((m.start(1), "pi-serial", m.group(1)))
    c = RE_SSHCMD.search(line)
    if c:
        for m in RE_USERHOST.finditer(line, c.end()):
            if not host_is_placeholder(m.group(2)):
                hits.append((m.start(2), "ssh-host", m.group(2)))
        for m in RE_SSH_L.finditer(line):
            if "@" not in m.group(1) and not host_is_placeholder(m.group(1)):
                hits.append((m.start(1), "ssh-host", m.group(1)))
    return hits


_base_scan = base.scan_line


def shell_words(line):
    """The line with shell quoting removed, as the shell would read each
    word: '...' kept literally, "..." with \\" \\\\ \\$ \\` unescaped,
    $'...' and $"..." without the $, an empty quote pair gone, and outside
    quotes a backslash before punctuation dropped (root\\@name). A backslash
    before a letter or digit stays (a printf `\\n` must not glue an n onto
    the word before it), and an unterminated quote is kept as a character
    (an apostrophe in prose)."""
    out = []
    i, n = 0, len(line)
    while i < n:
        c = line[i]
        if c == "$" and i + 1 < n and line[i + 1] in "'\"":
            i += 1
            continue
        if c in "'\"":
            j = i + 1
            buf = []
            while j < n and line[j] != c:
                if c == '"' and line[j] == "\\" and j + 1 < n \
                        and line[j + 1] in '"\\$`':
                    j += 1
                buf.append(line[j])
                j += 1
            if j < n:
                out.extend(buf)
                i = j + 1
                continue
            out.append(c)
            i += 1
            continue
        if c == "\\" and i + 1 < n and not line[i + 1].isalnum() \
                and not line[i + 1].isspace():
            out.append(line[i + 1])
            i += 2
            continue
        out.append(c)
        i += 1
    return "".join(out)


def scan_line(line):
    if base.MARKER in line:
        return []
    hits = _base_scan(line) + extra_hits(line)
    plain = shell_words(line)
    if plain != line:  # what only the unquoted form shows: quoting hid it
        seen = {(cls, text) for _c, cls, text in hits}
        for h in _base_scan(plain) + extra_hits(plain):
            if (h[1], h[2]) not in seen:
                seen.add((h[1], h[2]))
                hits.append(h)
    return sorted(hits)


base.scan_line = scan_line  # the imported main() then reports the new classes


def scan_files(paths):
    count = 0
    for p in paths:
        try:
            with open(p, encoding="utf-8", errors="replace") as f:
                for n, line in enumerate(f, 1):
                    for _c, cls, text in scan_line(line.rstrip("\n")):
                        print("%s:%d: %s: %s" % (p, n, cls, base.mask(text)))
                        count += 1
        except OSError as e:
            sys.stderr.write("check-redaction: %s\n" % e)
            return 2
    if count:
        sys.stderr.write("check-redaction: %d hit(s)\n" % count)
        return 1
    return 0


def dir_files(d):
    out = []
    for root, dirs, names in os.walk(d, followlinks=False):
        dirs.sort()
        for n in sorted(names):
            p = os.path.join(root, n)
            if os.path.isfile(p) and not os.path.islink(p):
                out.append(p)
    return out


def main(argv):
    if len(argv) >= 2 and argv[1] in ("-h", "--help"):
        print(__doc__.strip())
        return 0
    if len(argv) >= 2 and argv[1] == "--files":
        return scan_files(argv[2:])
    if len(argv) >= 2 and all(os.path.isdir(a) or os.path.isfile(a)
                              for a in argv[1:]):
        files = []
        for d in argv[1:]:
            files.extend(dir_files(d) if os.path.isdir(d) else [d])
        return scan_files(files)
    if len(argv) > 2:
        print(__doc__.strip())
        return 2
    rng = argv[1] if len(argv) == 2 else "origin/main...HEAD"
    return base.main([argv[0], rng])


if __name__ == "__main__":
    sys.exit(main(sys.argv))
