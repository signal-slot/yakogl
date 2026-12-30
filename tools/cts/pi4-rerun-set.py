#!/usr/bin/env python3
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
"""The Pi 4 dEQP-GLES3 images a set of cases needs rerun (host only).

  tools/cts/pi4-rerun-set.py [options] [CASES]
  tools/cts/pi4-rerun-set.py [options] --fixed-after SHA --families FILE

Input: case names or globs (fnmatch, case sensitive; '#' lines and blanks
skipped), one per line, from the file CASES or stdin ('-' too); a glob must
select at least one case of the mustpass list and a plain name must be in it,
else it is an error (exit 1, nothing printed).

A families rule is not held to that: it classifies every case a board ran,
which may include cases outside the mustpass list. A --families glob that
selects no mustpass case never ends the run; each is named on stderr with its
rule, so that a typo stays visible. A plain name that a tree filter selects
adds its image (and counts in it); a plain name that no filter selects, and
every such glob (the cases it stands for are not listed anywhere), is left
out.

  --families FILE   a families file (tools/cts/pi4-gles3-families.txt: one
                    rule a line, the first match wins). With --fixed-after SHA
                    the case globs of every rule whose 4th column names a
                    commit are added to the input. "<commit>" is a sha or
                    "<sha>@<date>"; "pending:<item>" and "-" or an empty 4th
                    column are not a commit and are left out. A commit counts as
                    "after SHA" when git knows both and the commit is not SHA or
                    one of its ancestors (the build SHA already holds it); when
                    git does not know one of them the rule is taken (the safe
                    side: one image too many, never one too few).
  --fixed-after SHA the build the last board run was made at (needs --families)
  --notpass TSV     limit the cases to the rows of TSV that are not Pass
                    ("[<record>:]<Status> <case>", or "<Status>\\t<case>[\\t...]",
                    leading blanks allowed: the output of tools/cts/slices.py
                    state --board pi4 --set gles3 --cases
                    Fail,NotSupported,QualityWarning,ResourceError; '#' lines and
                    lines without a dEQP case are skipped)
  --tree FILE       default tools/cts/pi4-gles3-tree.txt
  --mustpass FILE   default tools/cts/gles3-mustpass.txt
  --cases           also print each selected case, indented, under its image

Output, one line per image in tree order: "<LABEL>\\t<case count>", the label of
the tree's "# image <LABEL>:" line; the images that hold the cases, ready for
tools/board.sh. Re-split labels (S03a2b, T17aa, ...) are the tree's own lines,
resolved the way tools/cts/pi4-gles3-resplit.py does (its expand and
read_rows): a case belongs to the image whose filter selects it. A final
"total" line is not printed: sum the second column.
"""
import fnmatch
import importlib.util
import os
import re
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))


class Error(Exception):
    pass


def load_resplit():
    spec = importlib.util.spec_from_file_location(
        'pi4_gles3_resplit', os.path.join(HERE, 'pi4-gles3-resplit.py'))
    m = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(m)
    return m


def lines_of(text):
    return [l.strip() for l in text.split('\n') if l.strip() and not l.lstrip().startswith('#')]


def case_to_label(rs, tree_text, mustpass):
    """({case: label}, [labels in tree order]); a case in two images or in none is an error."""
    lines, rows = rs.read_rows(tree_text)
    order = sorted(rows, key=lambda k: rows[k][1])
    owner = {}
    for lab in order:
        for c in rs.expand(lines[rows[lab][1]].strip(), mustpass):
            if c in owner:
                raise Error('the tree selects %s twice (%s, %s)' % (c, owner[c], lab))
            owner[c] = lab
    return owner, order


def git_is_ancestor(a, b):
    """True/False, None when git does not know one of them."""
    try:
        r = subprocess.run(['git', '-C', REPO, 'merge-base', '--is-ancestor', a, b],
                           capture_output=True, timeout=60)
    except (OSError, subprocess.SubprocessError):
        return None
    return {0: True, 1: False}.get(r.returncode)


def family_globs(path, after):
    """[(rule, glob)] of the rules fixed after `after`."""
    out = []
    for l in open(path):
        l = l.rstrip('\n')
        if not l.strip() or (l.startswith('#') and not re.match(r'#\d', l)):
            continue
        f = l.split('\t')
        if len(f) < 4:
            continue
        commit = f[3].strip().split('@')[0]
        if not commit or commit == '-' or commit.startswith('pending:'):
            continue
        if git_is_ancestor(commit, after) is True:
            continue
        out += [(f[0], g) for g in f[1].split(',') if g]
    return out


def notpass_cases(path):
    cases = set()
    for l in open(path):
        if not l.strip() or l.startswith('#'):
            continue
        m = re.match(r'^\s*(?:[^\s:]+:)?(\w+)\s+(dEQP-\S+)', l)
        if m and m.group(1) != 'Pass':
            cases.add(m.group(2))
    return cases


def is_glob(p):
    return any(ch in p for ch in '*?[')


def matches(p, mustpass, known):
    """The mustpass cases the glob or plain name p selects."""
    if is_glob(p):
        return [c for c in mustpass if fnmatch.fnmatchcase(c, p)]
    return [p] if p in known else []


def select(patterns, mustpass):
    known = set(mustpass)
    chosen = set()
    for p in patterns:
        hit = matches(p, mustpass, known)
        if not hit:
            raise Error('%s selects no case of the mustpass list' % p if is_glob(p)
                        else '%s is not a case of the mustpass list' % p)
        chosen.update(hit)
    return chosen


def select_families(rs, tree_text, globs, mustpass):
    """(mustpass cases, {case outside the list: [labels]}) of the families'
    (rule, glob) pairs; every glob with no mustpass case is named on stderr."""
    known = set(mustpass)
    lines, rows = rs.read_rows(tree_text)
    chosen, outside = set(), {}
    for rule, p in globs:
        hit = matches(p, mustpass, known)
        if hit:
            chosen.update(hit)
            continue
        labs = [] if is_glob(p) else [
            lab for lab, (_, fi) in rows.items() if rs.expand(lines[fi].strip(), [p])]
        if labs:
            outside[p] = labs
            what = 'not in the mustpass list, image %s by the tree filter' % ','.join(labs)
        else:
            what = 'selects no mustpass case, left out'
        print('pi4-rerun-set: rule %s: %s: %s' % (rule, p, what), file=sys.stderr)
    return chosen, outside


def main(argv):
    opts = {'--tree': os.path.join(HERE, 'pi4-gles3-tree.txt'),
            '--mustpass': os.path.join(HERE, 'gles3-mustpass.txt')}
    families = after = notpass = src = None
    show = False
    i = 1
    try:
        while i < len(argv):
            a = argv[i]
            if a in ('--families', '--fixed-after', '--notpass', '--tree', '--mustpass') and i + 1 < len(argv):
                v = argv[i + 1]
                i += 2
                if a == '--families':
                    families = v
                elif a == '--fixed-after':
                    after = v
                elif a == '--notpass':
                    notpass = v
                else:
                    opts[a] = v
            elif a == '--cases':
                show = True
                i += 1
            elif (a.startswith('-') and a != '-') or src is not None:
                print(__doc__, file=sys.stderr)
                return 2
            else:
                src = a
                i += 1
        if (after is None) != (families is None) and after is not None:
            raise Error('--fixed-after needs --families')
        rs = load_resplit()
        mustpass = rs.read_mustpass(opts['--mustpass'])
        patterns = []
        if src is not None or (families is None and not sys.stdin.isatty()):
            text = sys.stdin.read() if src in (None, '-') else open(src).read()
            patterns += lines_of(text)
        globs = []
        if families is not None:
            if after is None:
                raise Error('--families needs --fixed-after SHA')
            globs = family_globs(families, after)
        if not patterns and families is None and src is None:
            print(__doc__, file=sys.stderr)
            return 2
        chosen = select(patterns, mustpass)
        tree_text = open(opts['--tree']).read()
        more, outside = select_families(rs, tree_text, globs, mustpass)
        chosen |= more | set(outside)
        if notpass:
            chosen &= notpass_cases(notpass)
        owner, order = case_to_label(rs, tree_text, mustpass)
        rank = {c: n for n, c in enumerate(mustpass)}
        per = {}
        for c in sorted(chosen, key=lambda c: (rank.get(c, len(rank)), c)) if show else chosen:
            for lab in outside.get(c) or [owner[c]]:
                per.setdefault(lab, []).append(c)
    except (Error, OSError) as e:
        print('pi4-rerun-set: %s' % e, file=sys.stderr)
        return 1
    for lab in order:
        if lab in per:
            print('%s\t%d' % (lab, len(per[lab])))
            if show:
                for c in per[lab]:
                    print('  ' + c)
    return 0


if __name__ == '__main__':
    sys.exit(main(sys.argv))
