#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Self-test of tools/env/gate-deps.sh, and of the two workflows' use of it.
#
# gate-deps.sh runs on a small deps.toml of this test's own (DEPS_TOML) in a
# scratch layout under $TMPDIR: a warm machine, a cold one, a failed build,
# --warm, the usage. No network; nothing outside the scratch directory is
# written.
#
# The workflows (.github/workflows/gate.yml and gate-warm.yml, read as they
# are; tools/check.sh maps both to this row, scope gateyml): every dependency
# build of a gate job goes through gate-deps.sh, the entries gate.yml names
# are entries of the gate's set that have a build, and gate-warm.yml warms.

set -u
here=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)
root=$(cd "$here/../.." && pwd -P)
deps=$here/gate-deps.sh
work=$(mktemp -d "${TMPDIR:-/tmp}/gate_deps_selftest.XXXXXX") || exit 1
trap 'rm -rf -- "$work"' EXIT
fail=0
ok() { echo "ok   $1"; }
bad() { echo "FAIL $1"; fail=1; }
# has NAME WANT GOT / hasnt NAME WANT GOT: GOT contains WANT, or does not
has() { case "$3" in *"$2"*) ok "$1" ;; *) bad "$1: wanted '$2' in: $3" ;; esac; }
hasnt() { case "$3" in *"$2"*) bad "$1: found '$2' in: $3" ;; *) ok "$1" ;; esac; }
rc_is() { if [ "$3" -eq "$2" ]; then ok "$1"; else bad "$1: exit $3, wanted $2"; fi; }

export CCFARM_DEPS_DIR=$work/layout
unset CONNECTED_DEPS_DIR GITHUB_STEP_SUMMARY
export DEPS_TOML=$work/deps.toml
cat > "$DEPS_TOML" <<'EOF'
[[dep]]
name = "A"
path = "a"
marker = "a/done"
build = 'mkdir -p "$DEPS/a" && touch "$DEPS/a/done"'

[[dep]]
name = "B"
path = "b"
marker = "b/done"
requires = ["A"]
build = 'mkdir -p "$DEPS/b" && touch "$DEPS/b/done"'

[[dep]]
name = "D"
path = "d"
marker = "d"
build = 'echo "the reason D failed" >&2; exit 1'

[[dep]]
name = "E"
path = "e"
marker = "e"
build = 'touch "$DEPS/e"'
EOF
host=$(hostname)

# --- a cold machine: the entries are built, the job goes on, loudly ---------
sum=$work/summary.md
out=$(GITHUB_STEP_SUMMARY=$sum "$deps" B 2>&1); rc=$?
rc_is "cold: the entries are built and the step passes" 0 "$rc"
has "cold: a warning annotation" "::warning title=cold gate machine::$host built 2 dependency entries its image lacks (A " "$out"
printf '%s\n' "$out" | grep -Eq '^::warning .*\(A [0-9]+ s, B [0-9]+ s; [0-9]+ s in all\)' &&
  ok "cold: each built entry with its seconds, the required one too" || bad "cold: the entries and seconds: $out"
has "cold: the warning names the workflow that warms the image" "gate-warm workflow" "$out"
has "cold: deps-env.sh's own lines stay in the log" "built    B  $work/layout/b/done" "$out"
has "cold: the job's summary has the warning" "**cold gate machine** (warning): $host built 2 dependency entries" "$(cat "$sum" 2>/dev/null)"

# --- a warm machine: nothing built, nothing annotated ------------------------
rm -f "$sum"
out=$(GITHUB_STEP_SUMMARY=$sum "$deps" B A 2>&1); rc=$?
rc_is "warm: the step passes" 0 "$rc"
has "warm: said in one line" "gate-deps: warm: every entry was in the image" "$out"
hasnt "warm: no annotation" "::" "$out"
[ ! -e "$sum" ] && ok "warm: nothing in the job's summary" || bad "warm: summary: $(cat "$sum")"

# --- one cold entry: the singular -------------------------------------------
out=$("$deps" E 2>&1); rc=$?
has "one cold entry: the warning counts one" "built 1 dependency entry its image lacks (E " "$out"
[ -e "$work/layout/e" ] && ok "one cold entry: it is there afterwards" || bad "E was not built"

# --- a build that fails: at once, with its output, as an error ---------------
rm -rf "$work/layout"
out=$(GITHUB_STEP_SUMMARY=$sum "$deps" A D E 2>&1); rc=$?
rc_is "failed build: the step fails" 1 "$rc"
has "failed build: an error annotation names the entry" "::error title=gate dependencies::$host could not make D (deps-env.sh exit 1, after " "$out"
has "failed build: the error names what was built before it" "built before it: A " "$out"
case "$out" in *"the reason D failed"*"failed   D: the build exited 1"*"::error "*) ok "failed build: the build's output, then failed, then the annotation" ;;
  *) bad "failed build: the order of the output: $out" ;; esac
hasnt "failed build: the entries after it are not built" "start    E" "$out"
[ ! -e "$work/layout/e" ] && ok "failed build: E is not there" || bad "E was built after D failed"
hasnt "failed build: no cold warning beside the error" "::warning" "$out"
has "failed build: the job's summary has the error" "**gate dependencies** (error): $host could not make D" "$(cat "$sum" 2>/dev/null)"

# --- --warm: every entry of the set, a notice for what it built --------------
rm -rf "$work/layout"
sed -i 's/^build = .echo "the reason D failed".*$/build = '"'"'touch "$DEPS\/d"'"'"'/' "$DEPS_TOML"
out=$("$deps" --warm 2>&1); rc=$?
rc_is "--warm: every entry is built" 0 "$rc"
has "--warm: a notice, not a warning" "::notice title=gate image warmed::$host built 4 dependency entries the image lacked (A " "$out"
hasnt "--warm: no warning" "::warning" "$out"
for e in a/done b/done d e; do
  [ -e "$work/layout/$e" ] || bad "--warm: $e is missing"
done
out=$("$deps" --warm 2>&1); rc=$?
rc_is "--warm on a warm machine passes" 0 "$rc"
has "--warm on a warm machine: one line" "gate-deps: warm: every entry was in the image" "$out"
# an entry without a build (the firmware header) that is missing: the image
# cannot be made here, and the job says so
printf '\n[[dep]]\nname = "N"\npath = "n"\nmarker = "n"\nnote = "copied by hand"\n' >> "$DEPS_TOML"
out=$("$deps" --warm 2>&1); rc=$?
rc_is "--warm fails on an entry nothing can build" 1 "$rc"
has "--warm: the error names it" "::error title=gate dependencies::$host could not make N " "$out"

# --- usage -------------------------------------------------------------------
out=$("$deps" 2>&1); rc=$?
rc_is "no argument: usage, exit 2" 2 "$rc"
has "no argument: the usage names both forms" "gate-deps.sh --warm" "$out"
out=$("$deps" --warm A 2>&1); rc=$?
rc_is "--warm takes no entry" 2 "$rc"
out=$("$deps" --nosuch 2>&1); rc=$?
rc_is "an unknown option: exit 2" 2 "$rc"
out=$("$deps" NOSUCH 2>&1); rc=$?
rc_is "an unknown entry fails the step" 1 "$rc"
has "an unknown entry: deps-env.sh's message" "unknown entry NOSUCH" "$out"

# --- the workflows, as they are ----------------------------------------------
unset DEPS_TOML
out=$(python3 -I - "$root" <<'PY' 2>&1
import re, sys, tomllib
from pathlib import Path

root = Path(sys.argv[1])
deps = {e["name"]: e for e in tomllib.load(open(root / "tools/cts/deps.toml", "rb"))["dep"]}
flows = {n: (root / ".github/workflows" / n).read_text() for n in ("gate.yml", "gate-warm.yml")}
# what a step runs: the lines that are not comments
code = {n: "\n".join(l for l in t.splitlines() if not l.lstrip().startswith("#")) for n, t in flows.items()}
bad = []
for n, c in code.items():
    if re.search(r"deps-env\.sh\s+--build", c):
        bad.append(f"{n} builds with deps-env.sh itself, not through gate-deps.sh")
calls = re.findall(r"tools/env/gate-deps\.sh((?:[ \t]+(?:\\\n[ \t]*)?[A-Z0-9_]+)+)", code["gate.yml"])
if len(calls) != 1:
    bad.append(f"gate.yml calls gate-deps.sh with entries {len(calls)} times, not once")
names = re.findall(r"[A-Z0-9_]+", calls[0]) if calls else []
for name in names:
    e = deps.get(name)
    if e is None:
        bad.append(f"gate.yml names {name}, which deps.toml does not have")
    elif "board" in e or "build" not in e:
        bad.append(f"gate.yml names {name}: not an entry of the gate's set with a build")
# the corpora of check.sh's V3D 7.1 corpus rows are made on a machine without them
for name in ("DEQP_GLES2_TEST_DIR", "DEQP_ES2_PROGRAMS"):
    if name not in names:
        bad.append(f"gate.yml does not build {name}")
if not re.search(r"tools/env/gate-deps\.sh --warm\b", code["gate-warm.yml"]):
    bad.append("gate-warm.yml does not run gate-deps.sh --warm")
if not re.search(r"deps-env\.sh --check\b", code["gate-warm.yml"]):
    bad.append("gate-warm.yml does not judge the machine with deps-env.sh --check")
if "self-hosted, Linux, X64, yakogl-gate" not in code["gate-warm.yml"]:
    bad.append("gate-warm.yml does not run on the gate's pool")
# only main's own tree may become the image: never a pull request's code
on = re.search(r"^on:\n((?:[ \t]+.*\n|\n)+)", flows["gate-warm.yml"], re.M)
if not on or "pull_request" in on.group(1) or not re.search(r"^  push:\n    branches: \[main\]$", on.group(1), re.M):
    bad.append("gate-warm.yml's triggers: a push to main (and a dispatch), no pull request")
print("; ".join(bad) or "same")
PY
)
has "the workflows build dependencies through gate-deps.sh only, with entries of the gate's set" "same" "$out"

if [ "$fail" -eq 0 ]; then echo "gate_deps_selftest: all ok"; else echo "gate_deps_selftest: FAIL"; fi
exit "$fail"
