#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""What no board slice keeps, replaced before it is written: the redactor of
tools/cts/mali-deqp-run.sh and tools/cts/pf-deqp-slice.py."""
import os
import re

IPV4 = re.compile(r'(?<![\d.])(?:\d{1,3}\.){3}\d{1,3}(?![\d.])')
IPV6 = re.compile(r'\b(?:[0-9A-Fa-f]{1,4}:){7}[0-9A-Fa-f]{1,4}\b'
                  r'|\b[0-9A-Fa-f]{1,4}(?::[0-9A-Fa-f]{1,4})*::(?:[0-9A-Fa-f]{1,4}(?::[0-9A-Fa-f]{1,4})*)?\b')
MAC = re.compile(r'\b(?:[0-9A-Fa-f]{2}[:-]){5}[0-9A-Fa-f]{2}\b')
SERIAL = re.compile(r'(serial(?:[ _-]?(?:no|number))?\s*[:=#]?\s*)[0-9A-Za-z-]{4,}', re.I)
HOME = re.compile(r'/(home|Users)/[^/\s]+')


def redactor():
    """Every word the slice must not keep: REDACT_WORDS (the runner's: the
    board's host and login, this host's names and user) and the values of
    YAKOGL_REDACTION_PRIVATE / _FILE (the release scan's private list)."""
    words = [w for w in os.environ.get('REDACT_WORDS', '').split('\n') if w]
    priv = os.environ.get('YAKOGL_REDACTION_PRIVATE', '').replace(';', '\n')
    pf = os.environ.get('YAKOGL_REDACTION_PRIVATE_FILE')
    if pf and os.path.isfile(pf):
        priv += '\n' + open(pf).read()
    for l in priv.splitlines():
        l = l.split('#', 1)[0]
        if ':' in l:
            v = l.split(':', 1)[1].strip().strip('"\'')
            if v:
                words.append(v)
    words = sorted({w for w in words if w and w != 'root'}, key=len, reverse=True)
    pats = [re.compile(r'(?<![\w.-])' + re.escape(w) + r'(?![\w-])', re.I) for w in words]

    def red(s):
        for p in pats:
            s = p.sub('<host>', s)
        s = MAC.sub('<mac>', s)
        s = IPV6.sub('<addr>', s)
        s = IPV4.sub('<addr>', s)
        s = SERIAL.sub(lambda m: m.group(1) + '<serial>', s)
        # the whole prefix: mali-slice-readme.py refuses a bare '/home/' too
        s = HOME.sub('<home>', s)
        return s
    return red
