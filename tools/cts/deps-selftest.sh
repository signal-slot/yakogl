#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/deps-selftest.sh
#
# Host-only checks of tools/cts/deps-env.sh (deps_env.py) and deps.toml: the
# real deps.toml against an empty scratch layout (names, aliases, board sets,
# markers, packages), and --build / --build-missing against a small fake
# deps.toml (DEPS_TOML) whose downloads are file:// URLs in the scratch
# directory, and the retry of a cut download against a stand-in urlopen. No
# network, nothing outside the scratch directory is written.
set -u

HERE=$(cd "$(dirname "$0")" && pwd)
ENV_SH=$HERE/deps-env.sh
fail=0
ok()  { printf '  ok    %s\n' "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
# check NAME WANT GOT: GOT must contain WANT
check() { case "$3" in *"$2"*) ok "$1" ;; *) bad "$1: wanted '$2' in: $3" ;; esac; }
absent() { case "$3" in *"$2"*) bad "$1: found '$2' in: $3" ;; *) ok "$1" ;; esac; }

T=$(mktemp -d "${TMPDIR:-/tmp}/deps-selftest.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
L=$T/layout
mkdir -p "$L"
export CCFARM_DEPS_DIR=$L
unset CONNECTED_DEPS_DIR   # connected sets it; it would win over the test layout

# --- which directory is the layout -----------------------------------------
H=$T/home
mkdir -p "$H/.local/share/ccfarm/deps/yakogl"
out=$(env -u CCFARM_DEPS_DIR HOME=$H "$ENV_SH" --layout 2>&1)
check "--layout: the old directory on a machine with only it" "$H/.local/share/ccfarm/deps/yakogl" "$out"
mkdir -p "$H/.local/share/connected/deps/yakogl"
out=$(env -u CCFARM_DEPS_DIR HOME=$H "$ENV_SH" --layout 2>&1)
check "--layout: connected's directory once it exists" "$H/.local/share/connected/deps/yakogl" "$out"
out=$(env -u CCFARM_DEPS_DIR CONNECTED_DEPS_DIR=$L HOME=$H "$ENV_SH" --layout 2>&1)
check "--layout: CONNECTED_DEPS_DIR first" "$L" "$out"
out=$("$ENV_SH" --layout 2>&1)
check "--layout: CCFARM_DEPS_DIR (connected sets both names)" "$L" "$out"

# --- the real deps.toml, an empty layout ------------------------------------
out=$("$ENV_SH" --check 2>&1); rc=$?
[ "$rc" -eq 1 ] && ok "--check on an empty layout exits 1" || bad "--check on an empty layout: rc $rc"
check "--check names the layout" "layout   $L" "$out"
check "--check marks a missing entry" "missing  ZEPHYR_WS  $L/zephyr-ws/.west/config" "$out"
check "--check has the MESA_PAN_TREE marker" "missing  MESA_PAN_TREE  $L/mesa-pan/mesa-26.2.1/build-pan/build.ninja" "$out"
check "--check counts the entries" "entries missing in $L" "$out"
check "--check accepts the layout itself as a marker" "ok       GLSL2USC_CACHE  $L" "$out"
absent "--check without a board has no board entry" DEQP_WORK "$out"
check "--check has the Mali firmware entry" "missing  MALI_CSFFW  $L/mali-csffw/mali_csffw.bin" "$out"
check "--check has the rustup target entry" "RUST_TARGET_AARCH64_LINUX  $(rustc --print sysroot)/lib/rustlib/aarch64-unknown-linux-gnu/lib" "$out"

out=$("$ENV_SH" 2>&1)
check "env prints a name" "ZEPHYR_WS=$L/zephyr-ws" "$out"
check "env prints an alias" "ZEPHYR_WORKSPACE=$L/zephyr-ws" "$out"
check "env prints MESA_PAN_TREE" "MESA_PAN_TREE=$L/mesa-pan/mesa-26.2.1" "$out"
[ -d "$L/glsl2usc-cache" ] && ok "env makes GLSL2USC_CACHE" || bad "env did not make GLSL2USC_CACHE"
# --present: only the entries whose marker is there, aliases with them
out=$("$ENV_SH" --present 2>&1)
absent "--present leaves out a missing tree" "ZEPHYR_WS=" "$out"
absent "--present leaves out a missing tree's alias" "ZEPHYR_WORKSPACE=" "$out"
absent "--present leaves out MESA_PAN_TREE without its build" "MESA_PAN_TREE=" "$out"
check "--present prints an entry whose marker is the layout" "GLSL2USC_CACHE=$L" "$out"
mkdir -p "$L/zephyr-ws/.west" && : > "$L/zephyr-ws/.west/config"
out=$("$ENV_SH" --present 2>&1)
check "--present prints a tree once its marker is there" "ZEPHYR_WS=$L/zephyr-ws" "$out"
check "--present prints that tree's alias" "ZEPHYR_WORKSPACE=$L/zephyr-ws" "$out"
rm -rf "$L/zephyr-ws"
out=$("$ENV_SH" imx8mp 2>&1)
check "a board adds its tree" "DEQP_WORK=$L/deqp-stage1-imx8mp" "$out"
check "a board adds a board=\"*\" entry" "NOSTD_PATCH_DIR=$L/nostd" "$out"
check "imx8mp adds IMX8MP_OUT" "IMX8MP_OUT=$L/imx8mp-out" "$out"
out=$("$ENV_SH" rpi_4b 2>&1)
absent "rpi_4b has no IMX8MP_OUT" IMX8MP_OUT "$out"
absent "rpi_4b has no MALI_DEQP_TOOLCHAIN" MALI_DEQP_TOOLCHAIN "$out"
out=$("$ENV_SH" rpi_5 2>&1)
check "rpi_5 adds its stage-1 tree" "DEQP_WORK=$L/deqp-stage1-rpi_5" "$out"
absent "rpi_5 has no IMX8MP_OUT" IMX8MP_OUT "$out"
out=$("$ENV_SH" nanopc_t6 2>&1)
check "nanopc_t6 adds MALI_DEQP_TOOLCHAIN" "MALI_DEQP_TOOLCHAIN=$L/debian-trixie-arm64-cross" "$out"
out=$("$ENV_SH" --check 2>&1)
absent "--check without a board has no MALI_DEQP_TOOLCHAIN" MALI_DEQP_TOOLCHAIN "$out"
# MALI_DEQP_TOOLCHAIN's build unpacks its .debs by name: every pinned input is
# unpacked, and every package it unpacks is a pinned input.
out=$(python3 -I - "$HERE/deps.toml" <<'PY' 2>&1
import re, sys, tomllib
d = next(e for e in tomllib.load(open(sys.argv[1], "rb"))["dep"] if e["name"] == "MALI_DEQP_TOOLCHAIN")
pinned = {i["url"].rsplit("/", 1)[1] for i in d["inputs"]}
used = set(re.findall(r"[\w.+-]+\.deb", d["build"]))
print("same" if pinned == used else f"pinned only: {sorted(pinned - used)} built only: {sorted(used - pinned)}")
PY
)
check "MALI_DEQP_TOOLCHAIN unpacks exactly its pinned packages" "same" "$out"
# MP2_QEMU (the uboot-mp2 qemu row's binary) is a gate entry: --check has it,
# and its build unpacks every pinned source by name and nothing else.
out=$("$ENV_SH" --check 2>&1)
check "--check has the MP2_QEMU entry" "missing  MP2_QEMU  $L/mp2-qemu/bin/qemu-system-aarch64" "$out"
out=$(python3 -I - "$HERE/deps.toml" <<'PY' 2>&1
import re, sys, tomllib
d = next(e for e in tomllib.load(open(sys.argv[1], "rb"))["dep"] if e["name"] == "MP2_QEMU")
pinned = {i["url"].rsplit("/", 1)[1] for i in d["inputs"]}
used = set(re.findall(r"[\w.+-]+\.tar\.(?:gz|xz)", d["build"]))
print("same" if pinned == used else f"pinned only: {sorted(pinned - used)} built only: {sorted(used - pinned)}")
PY
)
check "MP2_QEMU unpacks exactly its pinned sources" "same" "$out"
# HOST_DEQP_CTS (host-deqp-run.sh's CTS): a board-set entry of its own
# directory, marked by the target file host-deqp-run.sh checks, at the commit
# DEQP_WORK and DEQP_GLES3_TEST_DIR pin, applying the patch cts-build.sh applies.
out=$("$ENV_SH" --check 2>&1)
absent "--check without a board (the gate's) has no HOST_DEQP_CTS" HOST_DEQP_CTS "$out"
out=$("$ENV_SH" --check am62p 2>&1)
check "--check am62p has the HOST_DEQP_CTS entry" "missing  HOST_DEQP_CTS  $L/VK-GL-CTS-host/targets/yakogl/yakogl.cmake" "$out"
out=$("$ENV_SH" rpi_4b 2>&1)
check "a board prints HOST_DEQP_CTS" "HOST_DEQP_CTS=$L/VK-GL-CTS-host" "$out"
out=$(python3 -I - "$HERE/deps.toml" "$HERE" <<'PY' 2>&1
import re, sys, tomllib
from pathlib import Path
deps = {e["name"]: e for e in tomllib.load(open(sys.argv[1], "rb"))["dep"]}
here = Path(sys.argv[2])
d = deps["HOST_DEQP_CTS"]
pin = lambda e: set(re.findall(r"\b[0-9a-f]{40}\b", e["build"]))
bad = []
if not (pin(d) == pin(deps["DEQP_WORK"]) == pin(deps["DEQP_GLES3_TEST_DIR"])):
    bad.append(f"pins {pin(d)} {pin(deps['DEQP_WORK'])} {pin(deps['DEQP_GLES3_TEST_DIR'])}")
paths = {e["path"] for n, e in deps.items() if n != "HOST_DEQP_CTS" and "path" in e}
if d["path"] in paths or d["path"] in ("VK-GL-CTS", "VK-GL-CTS-gles3"):
    bad.append(f"path {d['path']} is shared")
if not re.search(r"git -C \"\$part\" apply \"\$repo/tools/cts/cts-yakogl-target\.patch\"", d["build"]):
    bad.append("no git apply of cts-yakogl-target.patch")
if "external/fetch_sources.py" not in d["build"]:
    bad.append("no external/fetch_sources.py")
patch = (here / "cts-yakogl-target.patch").read_text()
if "+++ b/" + d["marker"].split("/", 1)[1] not in patch:
    bad.append(f"the patch does not add the marker {d['marker']}")
run = (here / "host-deqp-run.sh").read_text()
if "targets/yakogl/yakogl.cmake" not in run:
    bad.append("host-deqp-run.sh does not check targets/yakogl/yakogl.cmake")
if "CTS=${CTS:-${HOST_DEQP_CTS:-" not in run:
    bad.append("host-deqp-run.sh does not default CTS to $HOST_DEQP_CTS")
if not re.search(r'mv "\$part" "\$DEPS/' + re.escape(d["path"]) + '"\n', d["build"]):
    bad.append("the build does not end with the rename of its .part")
print("; ".join(bad) or "same")
PY
)
check "HOST_DEQP_CTS pins 93bca01 in its own directory, applies the yakogl target and is host-deqp-run.sh's default CTS" "same" "$out"
# The two dEQP-GLES2 corpora of check.sh's V3D 7.1 corpus rows: in the gate's
# set, DEQP_GLES2_TEST_DIR at the CTS commit the other entries pin in a
# directory of its own, DEQP_ES2_PROGRAMS harvested on HOST_DEQP_CTS. That
# gate.yml builds both on a machine without them is
# tools/env/gate_deps_selftest.sh's check, the row a change of the workflow
# reaches.
out=$("$ENV_SH" --check 2>&1)
check "--check has the DEQP_GLES2_TEST_DIR entry" "missing  DEQP_GLES2_TEST_DIR  $L/VK-GL-CTS-gles2-data/data/gles2/shaders/conditionals.test" "$out"
check "--check has the DEQP_ES2_PROGRAMS entry" "missing  DEQP_ES2_PROGRAMS  $L/deqp-es2-programs-da11eb6b/index.tsv" "$out"
out=$(python3 -I - "$HERE/deps.toml" <<'PY' 2>&1
import re, sys, tomllib
deps = {e["name"]: e for e in tomllib.load(open(sys.argv[1], "rb"))["dep"]}
pin = lambda e: set(re.findall(r"\b[0-9a-f]{40}\b", e["build"]))
bad = []
g2 = deps["DEQP_GLES2_TEST_DIR"]
if pin(g2) != pin(deps["DEQP_GLES3_TEST_DIR"]):
    bad.append(f"DEQP_GLES2_TEST_DIR pins {pin(g2)}")
top = g2["path"].split("/", 1)[0]
if any(n != g2["name"] and e.get("path", "").split("/", 1)[0] == top for n, e in deps.items()):
    bad.append(f"DEQP_GLES2_TEST_DIR's directory {top} is shared")
pr = deps["DEQP_ES2_PROGRAMS"]
if pr.get("requires") != ["HOST_DEQP_CTS"] or "board" in pr:
    bad.append("DEQP_ES2_PROGRAMS: not a gate entry requiring HOST_DEQP_CTS")
print("; ".join(bad) or "same")
PY
)
check "the dEQP-GLES2 corpora: pinned like DEQP_GLES3_TEST_DIR, in the gate's set" "same" "$out"
out=$("$ENV_SH" nosuchboard 2>&1); rc=$?
[ "$rc" -eq 2 ] && ok "an unknown board exits 2" || bad "an unknown board: rc $rc"

out=$("$ENV_SH" --packages apt 2>&1)
check "apt packages: MESA_PAN_TREE's" "bison" "$out"
check "apt packages: libclc-21-dev" "libclc-21-dev" "$out"
n=$(printf '%s\n' "$out" | sort | uniq -d | wc -l)
[ "$n" -eq 0 ] && ok "apt packages are listed once" || bad "apt packages repeat"
out=$("$ENV_SH" --packages portage 2>&1)
check "portage packages" "dev-build/meson" "$out"
out=$("$ENV_SH" --packages yum 2>&1); rc=$?
[ "$rc" -eq 2 ] && ok "an unknown package family exits 2" || bad "an unknown family: rc $rc"

# --- --build against a fake deps.toml ---------------------------------------
printf 'payload\n' > "$T/a.tar"
sum=$(sha256sum "$T/a.tar" | cut -c1-64)
printf 'fake: %s\n' "$sum" > "$T/UPSTREAM"
cat > "$T/deps.toml" <<EOF
[[dep]]
name = "A"
aliases = ["A_ALIAS"]
path = "a"
marker = "a/done"
build = '''
echo run >> "\$DEPS/a.runs"
mkdir -p "\$DEPS/a.part"
cp "\$DEPS/downloads/a.tar" "\$DEPS/a.part/done"
mv "\$DEPS/a.part" "\$DEPS/a"
'''
[[dep.inputs]]
url = "file://$T/a.tar"
sha256 = "$sum"

[[dep]]
name = "B"
path = "b"
marker = "b/done"
requires = ["A"]
build = 'mkdir -p "\$DEPS/b" && cat "\$DEPS/a/done" > "\$DEPS/b/done"'

[[dep]]
name = "C"
path = "c"
marker = "c"
note = "not reproducible"

[[dep]]
name = "D"
path = "d"
marker = "d"
build = 'echo ran >> "\$DEPS/d.runs"; echo "the reason D failed" >&2; exit 1'

[[dep]]
name = "E"
path = "e"
marker = "e/done"
build = 'true'

[[dep]]
name = "F"
path = "f"
marker = "f"
build = 'mkdir -p "\$DEPS/f"'
[[dep.inputs]]
url = "file://$T/a.tar"
sha256 = "0000000000000000000000000000000000000000000000000000000000000000"

[[dep]]
name = "G"
path = "g"
marker = "g"
build = 'mkdir -p "\$DEPS/g"'
[[dep.inputs]]
url = "file://$T/a.tar"
sha256_from = "$T/UPSTREAM:fake"

[[dep]]
name = "H"
path = "h"
marker = "h"
build = '''
echo "H line 1"
echo "H line 2"
test -e "\$DEPS/no-such-file"
echo "H line 4"
'''

[[dep]]
name = "W"
path = "w-{board}"
marker = "w-{board}/done"
board = "*"
build = 'mkdir -p "\$DEPS/w-\$BOARD_NAME" && touch "\$DEPS/w-\$BOARD_NAME/done"'
EOF
export DEPS_TOML=$T/deps.toml

out=$("$ENV_SH" --build B 2>&1); rc=$?
[ "$rc" -eq 0 ] && ok "--build B (requires A) succeeds" || bad "--build B: rc $rc: $out"
check "--build makes the required entry first" "build    A" "$out"
[ "$(cat "$L/b/done" 2>/dev/null)" = payload ] && ok "B's build saw A's tree" || bad "B's marker is wrong"
out=$("$ENV_SH" --check 2>&1 | grep -E '^ok +(A|B) ' | wc -l)
[ "$out" -eq 2 ] && ok "--check turns A and B ok" || bad "--check ok lines for A and B: $out"
out=$("$ENV_SH" --build A_ALIAS B 2>&1); rc=$?
[ "$rc" -eq 0 ] && ok "--build of present entries succeeds (alias accepted)" || bad "--build again: rc $rc"
check "--build leaves a present entry alone" "present  A" "$out"
[ "$(wc -l < "$L/a.runs")" -eq 1 ] && ok "A's build ran once" || bad "A's build ran again"

out=$("$ENV_SH" --build C 2>&1); rc=$?
[ "$rc" -eq 1 ] && ok "--build of an entry without a build exits 1" || bad "--build C: rc $rc"
check "--build C prints the note" "not reproducible" "$out"
out=$("$ENV_SH" --build D 2>&1); rc=$?
[ "$rc" -eq 1 ] && ok "a failing build exits 1" || bad "--build D: rc $rc"
check "a failing build is named" "failed   D" "$out"
# Why it failed stands just above "failed", also when the output is a pipe
# (as here): what the build printed, then the command that ended it, between
# a start and an end line that carry the time and the duration.
case "$out" in *"start    D"*"the reason D failed"*"end      D  exit 1"*"failed   D: the build exited 1"*) ok "a failing build's output stands between its start and its failed line" ;;
  *) bad "a failing build's output before the failed line: $out" ;; esac
printf '%s\n' "$out" | grep -Eq '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:]{8}Z start    D$' &&
  ok "a build's start line carries the time" || bad "D's start line: $out"
printf '%s\n' "$out" | grep -Eq '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:]{8}Z end      D  exit 1  [0-9]+ s$' &&
  ok "a build's end line carries its exit status and duration" || bad "D's end line: $out"
absent "an explicit exit names no failed command" "of its build exited" "$out"
# H's third line is a command that fails and says nothing.
out=$("$ENV_SH" --build H 2>&1); rc=$?
[ "$rc" -eq 1 ] && ok "a build ended by a silent command exits 1" || bad "--build H: rc $rc"
case "$out" in *"deps-env.sh: H: line 3 of its build exited 1: test -e \"\$DEPS/no-such-file\""*"failed   H: the build exited 1"*) ok "the command that ended a build is named with its line and status" ;;
  *) bad "the failed command of H: $out" ;; esac
check "the build's output before that command is there" "H line 2" "$out"
absent "nothing after the failed command ran" "H line 4" "$out"
# --fail-fast: the first entry that cannot be made ends the run.
out=$("$ENV_SH" --build --fail-fast H E B 2>&1); rc=$?
[ "$rc" -eq 1 ] && ok "--build --fail-fast exits 1 at a failing build" || bad "--build --fail-fast H E B: rc $rc"
check "--fail-fast names the entries it did not try" "--fail-fast: not tried: E B" "$out"
absent "--fail-fast does not build the next entry" "start    E" "$out"
check "--fail-fast names what was not made" "not made: H" "$out"
out=$("$ENV_SH" --build H E 2>&1); rc=$?
check "without --fail-fast every entry is tried" "not made: H E" "$out"
out=$("$ENV_SH" --build --fail-fast B A 2>&1); rc=$?
[ "$rc" -eq 0 ] && ok "--fail-fast changes nothing when every entry is made" || bad "--build --fail-fast B A: rc $rc: $out"
out=$("$ENV_SH" --check --fail-fast 2>&1); rc=$?
[ "$rc" -eq 2 ] && check "--fail-fast without a build is refused" "--fail-fast goes with --build" "$out" || bad "--check --fail-fast: rc $rc: $out"
out=$("$ENV_SH" --build E 2>&1); rc=$?
[ "$rc" -eq 1 ] && check "a build that leaves no marker fails" "build finished but" "$out" || bad "--build E: rc $rc"
out=$("$ENV_SH" --build F 2>&1); rc=$?
[ "$rc" -eq 1 ] && ok "a wrong sha256 exits 1" || bad "--build F: rc $rc"
check "a wrong sha256 is reported" "expected 0000" "$out"
[ ! -e "$L/f" ] && ok "a wrong sha256 builds nothing" || bad "F was built"
out=$("$ENV_SH" --build G 2>&1); rc=$?
[ "$rc" -eq 0 ] && ok "sha256_from reads the digest from a file" || bad "--build G: rc $rc: $out"
out=$("$ENV_SH" --build NOSUCH 2>&1); rc=$?
[ "$rc" -eq 2 ] && ok "--build of an unknown entry exits 2" || bad "--build NOSUCH: rc $rc"
out=$("$ENV_SH" --build W 2>&1); rc=$?
[ "$rc" -eq 2 ] && check "a per-board entry needs a board" "per board" "$out" || bad "--build W: rc $rc"

out=$(BOARD_NAME=am62p "$ENV_SH" --build-missing am62p 2>&1); rc=$?
[ "$rc" -eq 1 ] && ok "--build-missing exits 1 while an entry cannot be made" || bad "--build-missing: rc $rc"
check "--build-missing makes the board's entry" "built    W  $L/w-am62p/done" "$out"
check "--build-missing names what it could not make" "not made: C D E F H" "$out"
[ "$(wc -l < "$L/d.runs")" -eq 2 ] && ok "--build-missing retried D (still missing)" || bad "D's runs: $(cat "$L/d.runs")"

# The gate workflow builds MALI_CSFFW on a runner without it: the real
# entry's path, marker and build, on a stand-in download (file://, its own
# digest) named as the pinned URL names the firmware.
printf 'not the firmware\n' > "$T/mali_csffw.bin"
python3 -I - "$HERE/deps.toml" "$T" > "$T/mali.toml" <<'PY' || bad "the MALI_CSFFW entry: no stand-in made"
import hashlib, json, sys, tomllib
d = next(e for e in tomllib.load(open(sys.argv[1], "rb"))["dep"] if e["name"] == "MALI_CSFFW")
if d["inputs"][0]["url"].rsplit("/", 1)[1] != "mali_csffw.bin":
    sys.exit("MALI_CSFFW: the pinned URL does not name mali_csffw.bin, the download its build copies")
t = sys.argv[2]
sha = hashlib.sha256(open(f"{t}/mali_csffw.bin", "rb").read()).hexdigest()
q = json.dumps  # a JSON string is a TOML basic string
print(f'[[dep]]\nname = "M"\npath = {q(d["path"])}\nmarker = {q(d["marker"])}\nbuild = {q(d["build"])}')
print(f'[[dep.inputs]]\nurl = "file://{t}/mali_csffw.bin"\nsha256 = "{sha}"')
PY
out=$(DEPS_TOML=$T/mali.toml "$ENV_SH" --build M 2>&1); rc=$?
[ "$rc" -eq 0 ] && cmp -s "$T/mali_csffw.bin" "$L/mali-csffw/mali_csffw.bin" &&
  ok "MALI_CSFFW's build puts the pinned download at its marker" || bad "MALI_CSFFW's build: rc $rc: $out"
[ ! -e "$L/mali-csffw/mali_csffw.bin.part" ] && ok "MALI_CSFFW's build leaves no .part" || bad "MALI_CSFFW: .part left"

# A download whose connection is cut is tried again: one "Connection reset by
# peer" must not end a gate run before any row. An answer that will not change
# (404, a full disk, a wrong digest) is not tried again. urlopen and the waits are
# stand-ins: no network, no sleeping.
out=$(python3 -I - "$HERE" "$T" 2>&1 <<'PY'
import hashlib, io, pathlib, sys, urllib.error
sys.path.insert(0, sys.argv[1])
import deps_env
deps = pathlib.Path(sys.argv[2]) / "retry"
body = b"payload\n"
slept = []
deps_env.time.sleep = slept.append
def run(name, failures, sha=hashlib.sha256(body).hexdigest()):
    calls = []
    def urlopen(url, **kw):
        calls.append(url)
        if len(calls) <= len(failures):
            raise failures[len(calls) - 1]
        return io.BytesIO(body)
    deps_env.urllib.request.urlopen = urlopen
    del slept[:]
    try:
        deps_env.fetch({"url": f"https://example.invalid/{name}", "sha256": sha}, deps)
        end = "fetched"
    except deps_env.FetchError as e:
        end = f"FetchError: {e}"
    left = sorted(p.name for p in (deps / "downloads").glob("*.part"))
    print(f"{name}: {end}; tries {len(calls)}; waits {slept}; part {left}")
reset = urllib.error.URLError(ConnectionResetError(104, "Connection reset by peer"))
run("cut-once", [reset])
run("cut-always", [reset] * 9)
run("not-found", [urllib.error.HTTPError("u", 404, "Not Found", {}, None)] * 9)
run("server-error", [urllib.error.HTTPError("u", 503, "Service Unavailable", {}, None)])
run("disk-full", [OSError(28, "No space left on device")] * 9)
run("wrong-digest", [], sha="0" * 64)
PY
)
check "a cut download is tried again" "cut-once: fetched; tries 2; waits [5]; part []" "$out"
check "a download that is cut every time fails after 4 tries" \
  "cut-always: FetchError: <urlopen error [Errno 104] Connection reset by peer> (4 tries); tries 4; waits [5, 20, 60]; part []" "$out"
check "a 404 is not tried again" "not-found: FetchError: HTTP Error 404: Not Found; tries 1; waits []; part []" "$out"
check "a 503 is tried again" "server-error: fetched; tries 2; waits [5]; part []" "$out"
check "an error of the local file is not tried again" "disk-full: FetchError: [Errno 28] No space left on device; tries 1; waits []; part []" "$out"
check "a wrong sha256 is not tried again" "expected $(printf '%064d' 0); tries 1; waits []; part []" "$out"

echo
if [ "$fail" -eq 0 ]; then
  echo "== deps-selftest: all checks passed"
else
  echo "== deps-selftest: $fail check(s) FAILED" >&2
fi
[ "$fail" -eq 0 ]
