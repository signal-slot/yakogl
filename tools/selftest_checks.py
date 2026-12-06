# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""A self-test's checks must all run, with no count kept by hand: the Python
side of tools/selftest_checks.sh (issue #25329, the form of issue #25328
section 7).

A check is known by its call site: the line of the file that calls it. The
self-test's own check function calls sites.ran() first; ran() records the
line each check was called from. At the end sites.end() parses the file,
finds every call of a check function by its bare name (obj.check() is not
one), and compares the two sets: a check line that did not run fails, a check
that ran from a line the parse does not see (a call through a variable, from
another file) fails, and a run in which no check ran fails. A check in a loop
or in a helper called many times is one call site. A check that may rightly
not run is called through sites.optional(check) (bound to the name
<name>_if); its line is not required to run.

Use (python3 -I leaves the script's own directory off sys.path, so the
tools/ directory is added by hand):

    sys.path.append(TOOLS)          # the path of tools/
    from selftest_checks import Sites
    sites = Sites("check")          # the names of the check functions
    def check(cond, what):
        sites.ran()
        ...
    ...
    return 0 if sites.end() and not failed else 1

tools/selftest_checks_selftest.sh checks it.
"""
import ast
import os
import sys

_HERE = os.path.abspath(__file__)


def _optional(fn):
    def call(*args, **kw):
        return fn(*args, **kw)
    return call


_OPTIONAL = _optional(None).__code__


class Sites:
    def __init__(self, *names, path=None):
        self.names = set(names or ("check",))
        if path is None:
            path = sys._getframe(1).f_code.co_filename
        self.path = os.path.abspath(path)
        self.lines = set()
        self.foreign = []

    def ran(self):
        """Record the file's line of every check call on the stack."""
        f = sys._getframe(1)
        while f is not None and f.f_back is not None:
            name = f.f_code.co_name
            caller = f.f_back
            if name in self.names or f.f_code is _OPTIONAL:
                where = os.path.abspath(caller.f_code.co_filename)
                if where == self.path:
                    self.lines.add(caller.f_lineno)
                elif where != _HERE:
                    self.foreign.append("%s:%d" % (where, caller.f_lineno))
            f = caller

    def optional(self, fn):
        """fn as a check whose line need not run (call it as <name>_if)."""
        return _optional(fn)

    def scan(self):
        """{line: 'req' or 'opt'} for each call of a check in the file."""
        with open(self.path) as f:
            tree = ast.parse(f.read(), self.path)
        out = {}
        for node in ast.walk(tree):
            if not isinstance(node, ast.Call):
                continue
            # a bare name only: ap.error() is not the self-test's error()
            name = node.func.id if isinstance(node.func, ast.Name) else None
            if name in self.names:
                out.setdefault(node.lineno, "req")
            elif name and name.endswith("_if") and name[:-3] in self.names:
                out[node.lineno] = "opt"
        return out

    def problems(self):
        sites = self.scan()
        out = []
        for line in sorted(sites):
            if sites[line] == "req" and line not in self.lines:
                out.append("%s: the check at line %d did not run" % (self.path, line))
        for line in sorted(self.lines - set(sites)):
            out.append("%s: a check ran from line %d, which the scan does not see as a check call" % (self.path, line))
        for site in self.foreign:
            out.append("%s: a check ran from %s, outside the file" % (self.path, site))
        if not self.lines:
            out.append("%s: no check ran" % self.path)
        return out

    def end(self, out=sys.stderr):
        """True when every required check line ran; else prints why."""
        p = self.problems()
        for line in p:
            print(line, file=out)
        return not p

