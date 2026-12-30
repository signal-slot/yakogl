#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# mp2s_varname_check.sh - the DK standalone variables against ST's default env.
#
#   tools/mp2s_varname_check.sh [-s script.cmd] [-n note.md] [-f st-env.txt]
#
# Names the script sets (setenv / env set / setexpr targets) and the names the
# design note lists (section 3's variable table and the mp2s_* names of
# section 7) must agree. A listed name may be missing from the script's set
# commands only if the script reads it and the table's "written by" does not
# name the script.
#
# No name that is set may meet a name of ST's initial env (the fixture) or the
# deny list (bootcmd, bootcount, altbootcmd, bootlimit, upgrade_available,
# boot_targets, boot_prefixes). "Set" means a set command of the script, or a
# table row written by the runner or the script. A name that is only read may
# meet both.
#
# One kind of set is allowed on such a name, because it leaves ST's saved
# environment and boot flow as they were: a restore. The table says which
# variable holds the saved value (its row reads "`X` value ... restored"), the
# runner writes that variable and the script never gives it a value, and every
# set of X in the script is exactly: setenv X "${that variable}".
#
# Each conflict is printed as "CONFLICT: ..."; exit 1 on any, 0 if clean, 2 on
# a usage or input error. No board, no network.
set -u
root=$(cd "$(dirname "$0")/.." && pwd)
script=$root/driver/tools/mp2-standalone/mp2-standalone.cmd
note=$root/docs/notes/stm32mp257f-dk-standalone.md
fixture=$root/driver/tools/mp2-standalone/st-env/stm32mp25-dk-initial-env.txt
while getopts s:n:f: o; do
	case $o in
	s) script=$OPTARG ;; n) note=$OPTARG ;; f) fixture=$OPTARG ;;
	*) echo "usage: $0 [-s script] [-n note] [-f fixture]" >&2; exit 2 ;;
	esac
done
for f in "$script" "$note" "$fixture"; do
	[ -r "$f" ] || { echo "mp2s_varname_check: cannot read $f" >&2; exit 2; }
done

exec python3 -I - "$script" "$note" "$fixture" <<'PY'
import re, sys
script, note, fixture = sys.argv[1:4]
DENY = ["bootcmd", "bootcount", "altbootcmd", "bootlimit",
        "upgrade_available", "boot_targets", "boot_prefixes"]
NAME = re.compile(r"^[A-Za-z_][A-Za-z0-9_]*$")

def script_vars(path):
    """(name -> the words after the name of each set command, names read)"""
    sets, reads = {}, set()
    for line in open(path, encoding="utf-8"):
        if line.lstrip().startswith("#"):
            continue
        reads.update(re.findall(r"\$\{?([A-Za-z_][A-Za-z0-9_]*)", line))
        # a line may hold several commands: split on ; && || and then/else/do
        for cmd in re.split(r";|&&|\|\||\bthen\b|\belse\b|\bdo\b", line):
            w = cmd.split()
            while w and w[0] in ("if", "elif", "while", "!"):
                w = w[1:]
            if not w:
                continue
            if w[0] == "env" and len(w) > 1 and w[1] == "set":
                w = w[1:]
            elif not re.match(r"^(setenv|setexpr(\.[bwlq])?)$", w[0]):
                continue
            verb, args = w[0], w[1:]
            while args and args[0].startswith("-"):
                args = args[1:]
            if args and NAME.match(args[0]):
                # setexpr always gives a value: keep its verb so that it is
                # never taken for a restore.
                tail = args[1:] if verb in ("set", "setenv") else [verb] + args[1:]
                sets.setdefault(args[0], []).append(tail)
    return sets, reads

def note_vars(path):
    """(name -> "written by" cell or None, X -> the variable X is restored from)"""
    out, restores, sec = {}, {}, None
    for line in open(path, encoding="utf-8").read().split("\n"):
        m = re.match(r"^#+ (\d+)\. ", line)
        if m:
            sec = m.group(1)
        elif re.match(r"^## ", line):
            sec = None
        if sec == "3" and line.startswith("|"):
            cells = line.split("|") + ["", ""]
            names = re.findall(r"`([A-Za-z_][A-Za-z0-9_]*)`", cells[1])
            for n in names:
                out[n] = cells[2]
            for x in re.findall(r"`([A-Za-z_][A-Za-z0-9_]*)` value\b.*\brestored\b",
                                cells[3]):
                if len(names) == 1:
                    restores[x] = names[0]
        elif sec == "7":
            for n in re.findall(r"\b(mp2s_[a-z0-9_]+)\b(?!\*)", line):
                out.setdefault(n, None)
    out.pop("variable", None)
    return out, restores

def fixture_names(path):
    out = set()
    for line in open(path, encoding="utf-8", errors="replace"):
        if "=" in line:
            n = line.split("=", 1)[0]
            if NAME.match(n):
                out.add(n)
    return out

(sets, reads), (table, restores) = script_vars(script), note_vars(note)
s, d, st = set(sets), set(table), fixture_names(fixture)

def writers(n):
    """who the table says writes n; a section 7 name without a row: the script"""
    return "script" if table[n] is None else table[n]

def only_restored(n):
    src = restores.get(n)
    if (n not in sets or src not in table or "runner" not in writers(src)
            or "script" in writers(src) or any(sets.get(src, []))):
        return False
    ref = ("${%s}" % src, '"${%s}"' % src)
    return all(len(t) == 1 and t[0] in ref for t in sets[n])

bad = []
if not s:
    bad.append("no variable found in the script %s" % script)
if not d:
    bad.append("no variable found in the note %s" % note)
for n in sorted(s - d):
    bad.append("set by the script but not listed in the note: %s" % n)
for n in sorted(d - s):
    if "script" in writers(n) or n not in reads:
        bad.append("listed in the note but never set by the script: %s" % n)
written = s | {n for n in d if "script" in writers(n) or "runner" in writers(n)}
restored = {n for n in written if only_restored(n)}
for n in sorted((written - restored) & st):
    bad.append("collides with ST's default env (fixture): %s" % n)
for n in sorted((written - restored) & set(DENY)):
    bad.append("collides with the deny list: %s" % n)
for b in bad:
    print("CONFLICT: " + b)
if bad:
    sys.exit(1)
print("mp2s_varname_check: ok (%d names; none of ST's %d or the deny list is "
      "set, but to restore: %s)"
      % (len(s), len(st), " ".join(sorted(restored)) or "none"))
PY
