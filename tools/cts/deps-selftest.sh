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
# gate-row: row: tools   deps-selftest.sh (deps.toml and deps-env.sh --check / --build)
# gate-row: run: selftest_row tools/cts/deps-selftest.sh
set -u

# The inherited locale is not under test. A LC_ALL naming a locale this
# machine lacks (ja_JP.UTF-8 on the owner's host) makes every bash child
# print a setlocale warning on stderr; a build's log then holds one line more
# than the case that counts its lines expects. The test sets its own.
export LC_ALL=C.UTF-8
unset LANGUAGE

HERE=$(cd "$(dirname "$0")" && pwd)
ENV_SH=$HERE/deps-env.sh
# Every check line must run (tools/selftest_checks.sh): ok, check and absent
# are the checks.
# shellcheck source=tools/selftest_checks.sh
. "$HERE/../selftest_checks.sh"
checks_sites ok check absent
fail=0
pass() { printf '  ok    %s\n' "$1"; }
ok()  { checks_ran; pass "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }
# check NAME WANT GOT: GOT must contain WANT
check() { checks_ran; case "$3" in *"$2"*) pass "$1" ;; *) bad "$1: wanted '$2' in: $3" ;; esac; }
absent() { checks_ran; case "$3" in *"$2"*) bad "$1: found '$2' in: $3" ;; *) pass "$1" ;; esac; }

T=$(mktemp -d "${TMPDIR:-/tmp}/deps-selftest.XXXXXX") || exit 2
trap 'rm -rf "$T"' EXIT
L=$T/layout
mkdir -p "$L"
export CONNECTED_DEPS_DIR=$L   # the test layout (connected's own value would win over it)

# --- which directory is the layout -----------------------------------------
H=$T/home
mkdir -p "$H/.local/share/ccfarm/deps/yakogl"
out=$(env -u CONNECTED_DEPS_DIR HOME=$H "$ENV_SH" --layout 2>&1)
check "--layout: the old directory on a machine with only it" "$H/.local/share/ccfarm/deps/yakogl" "$out"
mkdir -p "$H/.local/share/connected/deps/yakogl"
out=$(env -u CONNECTED_DEPS_DIR HOME=$H "$ENV_SH" --layout 2>&1)
check "--layout: connected's directory once it exists" "$H/.local/share/connected/deps/yakogl" "$out"
out=$(HOME=$H "$ENV_SH" --layout 2>&1)
check "--layout: CONNECTED_DEPS_DIR first" "$L" "$out"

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
etna_line=$(printf '%s\n' "$out" | grep ' MESA_ETNA_TREE ')
check "--check names MESA_ETNA_TREE (outside deps.toml) and the script that builds it" "note     MESA_ETNA_TREE  outside deps.toml, not counted here: $L/mesa-etna-26.2.1/mesa-26.2.1, built by " "$etna_line"
check "--check's MESA_ETNA_TREE line names mesa-etna-build.sh" "/mesa-etna-build.sh" "$etna_line"
# the line does not follow the tree's state (check.sh's test cache key reads it)
mkdir -p "$L/mesa-etna-26.2.1"; : > "$L/mesa-etna-26.2.1/mesa-etna-build.done"
[ "$("$ENV_SH" --check 2>&1 | grep ' MESA_ETNA_TREE ')" = "$etna_line" ] && ok "--check's MESA_ETNA_TREE line is the same with a tree directory" || bad "--check's MESA_ETNA_TREE line changed with the tree directory"
rm -rf "$L/mesa-etna-26.2.1"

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
# UBOOT_V2023_10_SRC (the U-Boot source of the QEMU rows) is a gate entry:
# --check has it, its build unpacks its one pinned tarball, the gate job builds it (job_built),
# and the build scripts that read it fetch nothing themselves.
out=$("$ENV_SH" --check 2>&1)
check "--check has the UBOOT_V2023_10_SRC entry" "missing  UBOOT_V2023_10_SRC  $L/u-boot-v2023.10/Makefile" "$out"
out=$(python3 -I - "$HERE/deps.toml" "$HERE/../.." <<'PY' 2>&1
import re, sys, tomllib
from pathlib import Path
d = next(e for e in tomllib.load(open(sys.argv[1], "rb"))["dep"] if e["name"] == "UBOOT_V2023_10_SRC")
root = Path(sys.argv[2])
bad = []
pinned = [i["url"].rsplit("/", 1)[1] for i in d["inputs"]]
used = re.findall(r"[\w.+-]+\.tar\.bz2", d["build"])
if pinned != ["u-boot-2023.10.tar.bz2"] or used != pinned:
    bad.append(f"pinned {pinned} unpacked {used}")
if d.get("job_built") is not True:
    bad.append("not marked job_built (the gate job does not build it)")
for s in ("driver/tools/uboot-mp2/qemu/build-uboot.sh", "driver/tools/mp2-standalone/qemu/build-uboot.sh"):
    t = (root / s).read_text()
    if re.search(r"git (clone|fetch)|curl |wget |https?://", t):
        bad.append(f"{s} fetches")
    if "UBOOT_V2023_10_SRC" not in t:
        bad.append(f"{s} does not read UBOOT_V2023_10_SRC")
print("; ".join(bad) or "same")
PY
)
check "UBOOT_V2023_10_SRC unpacks its pinned tarball, the gate job builds it, the build scripts never fetch" "same" "$out"
# V3D_SHC (Mesa 26.2.1's v3d_shc, the 7.1 reference rows): a gate entry whose
# value is the binary inside its build tree (gltest_mesa71.sh reads the tree
# two levels up), built from the pinned Mesa tarball with this repository's
# v3d_shc.c and meson patch, by the gate job when its machine lacks it.
out=$("$ENV_SH" --check 2>&1)
check "--check has the V3D_SHC entry" "missing  V3D_SHC  $L/mesa-v3d/mesa-26.2.1/build-v3d/src/broadcom/v3d_shc" "$out"
out=$("$ENV_SH" --present 2>&1)
absent "--present leaves out V3D_SHC without its build" "V3D_SHC=" "$out"
mkdir -p "$L/mesa-v3d/mesa-26.2.1/build-v3d/src/broadcom" && : > "$L/mesa-v3d/mesa-26.2.1/build-v3d/src/broadcom/v3d_shc"
out=$("$ENV_SH" --present 2>&1)
check "--present prints V3D_SHC, the binary, once it is built" "V3D_SHC=$L/mesa-v3d/mesa-26.2.1/build-v3d/src/broadcom/v3d_shc" "$out"
check "--present prints MESA_V3D_TREE beside V3D_SHC when the binary's build-v3d is there" "MESA_V3D_TREE=$L/mesa-v3d/mesa-26.2.1" "$out"
rm -rf "$L/mesa-v3d"
out=$("$ENV_SH" 2>&1)
check "the plain mode prints V3D_SHC without a tree" "V3D_SHC=" "$out"
absent "the plain mode leaves out MESA_V3D_TREE without a tree" "MESA_V3D_TREE=" "$out"
mkdir -p "$L/mesa-v3d/mesa-26.2.1/src/broadcom"
out=$("$ENV_SH" 2>&1)
absent "the plain mode leaves out MESA_V3D_TREE for a tree without build-v3d" "MESA_V3D_TREE=" "$out"
mkdir -p "$L/mesa-v3d/mesa-26.2.1/build-v3d"
out=$("$ENV_SH" 2>&1)
check "the plain mode prints MESA_V3D_TREE, the source root, once build-v3d exists" "MESA_V3D_TREE=$L/mesa-v3d/mesa-26.2.1" "$out"
rm -rf "$L/mesa-v3d"
rm -rf "$L/mesa-v3d"
out=$(python3 -I - "$HERE/deps.toml" "$HERE/../.." <<'PY' 2>&1
import sys, tomllib
from pathlib import Path
d = next(e for e in tomllib.load(open(sys.argv[1], "rb"))["dep"] if e["name"] == "V3D_SHC")
root = Path(sys.argv[2])
bad = []
if not d["path"].endswith("/build-v3d/src/broadcom/v3d_shc") or d["marker"] != d["path"]:
    bad.append(f"path {d['path']} marker {d['marker']}: not the binary in build-v3d")
if [(i["url"].rsplit("/", 1)[1], i.get("sha256_from")) for i in d["inputs"]] != [
        ("mesa-26.2.1.tar.xz", "third_party/mesa-26.2.1/UPSTREAM:tarball-sha256")]:
    bad.append(f"inputs {d['inputs']}")
for f in ("tools/v3d/v3d_shc.c", "tools/v3d/mesa-v3d_shc.patch"):
    if f not in d["build"] or not (root / f).is_file():
        bad.append(f"the build does not use {f}")
if "src/broadcom/v3d_shc" not in d["build"].split("ninja", 1)[-1]:
    bad.append("the build does not make the v3d_shc target")
if d.get("job_built") is not True:
    bad.append("not marked job_built (the gate job does not build it)")
print("; ".join(bad) or "same")
PY
)
check "V3D_SHC is the v3d_shc of a tree built from the pinned Mesa tarball, built by the gate job" "same" "$out"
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
# set (gate.yml builds both), DEQP_GLES2_TEST_DIR at the CTS commit the other
# entries pin in a directory of its own, DEQP_ES2_PROGRAMS harvested on
# HOST_DEQP_CTS.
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
# the gate job builds the entries marked job_built (`deps-env.sh --build-job`)
for n in ("DEQP_GLES2_TEST_DIR", "DEQP_ES2_PROGRAMS"):
    if deps[n].get("job_built") is not True:
        bad.append(f"{n} is not marked job_built")
print("; ".join(bad) or "same")
PY
)
check "the dEQP-GLES2 corpora: pinned like DEQP_GLES3_TEST_DIR, in the gate's set, built by the gate job" "same" "$out"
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
build = '''
echo ran >> "\$DEPS/d.runs"
for i in \$(seq 1 300); do echo "d-filler-\$i"; done
echo "D-KNOWN-LAST-LINE: compiler said no" >&2
exit 1
'''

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
job_built = true
path = "g"
marker = "g"
build = 'mkdir -p "\$DEPS/g"'
[[dep.inputs]]
url = "file://$T/a.tar"
sha256_from = "$T/UPSTREAM:fake"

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
# The failed build's output: its last lines (stderr too) before the 'failed'
# line, with the log's path; the whole output in the log file.
case "$out" in
  *"D-KNOWN-LAST-LINE: compiler said no"*"---- end of $L/logs/D-"*"failed   D: the build exited 1"*)
    ok "a failed build's last line appears before its 'failed' line" ;;
  *) bad "a failed build's last line before 'failed': $out" ;;
esac
check "the tail is the last 200 lines and names the log" "---- last 200 of 301 line(s) of $L/logs/D-" "$out"
check "the tail starts 200 lines from the end" "d-filler-102" "$out"
absent "the tail leaves out the lines before it" "d-filler-101
" "$out"
grep -Eq "^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:]{8}Z start    D  log $L/logs/D-[0-9]{8}T[0-9]{6}Z(-[0-9]+)?\.log\$" <<<"$out" &&
  ok "a build has a timestamped start line naming its log" || bad "no start line: $out"
grep -Eq '^[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:]{8}Z end      D  exit 1  [0-9]+ s$' <<<"$out" &&
  ok "a build has a timestamped end line with its exit status and seconds" || bad "no end line: $out"
log=$(printf '%s\n' "$out" | sed -n 's/^.* start    D  log //p')
[ -f "$log" ] && grep -q '^d-filler-1$' "$log" && grep -q 'D-KNOWN-LAST-LINE' "$log" &&
  ok "the log file holds the whole output" || bad "the log file '$log' lacks the output"
out=$("$ENV_SH" --build B 2>&1)
absent "a build that is not run prints no start line" "start    B" "$out"
out=$("$ENV_SH" --build E 2>&1); rc=$?
[ "$rc" -eq 1 ] && check "a build that leaves no marker fails" "build finished but" "$out" || bad "--build E: rc $rc"
check "a build that leaves no marker prints its log too" "---- end of $L/logs/E-" "$out"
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

# --build-job builds the entries marked job_built (G) and nothing else
rm -rf "$L/g"
out=$("$ENV_SH" --build-job 2>&1); rc=$?
[ "$rc" -eq 0 ] && check "--build-job builds the marked entry" "built    G  $L/g" "$out" || bad "--build-job: rc $rc: $out"
absent "--build-job leaves an unmarked entry alone" "    D" "$out"
out=$("$ENV_SH" --build-job am62p 2>&1); rc=$?
[ "$rc" -eq 2 ] && ok "--build-job takes no board" || bad "--build-job am62p: rc $rc"
# job_built only on a board-less entry with a build
for bad_entry in 'board = "*"
build = "true"' 'note = "no build"' ; do
  printf '[[dep]]\nname = "J"\njob_built = true\npath = "j"\nmarker = "j"\n%s\n' "$bad_entry" > "$T/job.toml"
  out=$(DEPS_TOML=$T/job.toml "$ENV_SH" --check 2>&1); rc=$?
  [ "$rc" -eq 2 ] && check "job_built refused: ${bad_entry%%$'\n'*}" "job_built needs a board-less entry with a build" "$out" ||
    bad "job_built with ${bad_entry%%$'\n'*}: rc $rc: $out"
done

out=$(BOARD_NAME=am62p "$ENV_SH" --build-missing am62p 2>&1); rc=$?
[ "$rc" -eq 1 ] && ok "--build-missing exits 1 while an entry cannot be made" || bad "--build-missing: rc $rc"
check "--build-missing makes the board's entry" "built    W  $L/w-am62p/done" "$out"
check "--build-missing names what it could not make" "not made: C D E F" "$out"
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

# --- a stale gate image: the environment step's warm check ------------------
# The path of four pull-request runs that spent 16-34 minutes in the
# environment step (issue #32502): a machine whose image is not a current
# generation lacks job_built entries, and the step built them. The warm check
# (tools/env/gate-warm-check.sh, run first by .github/actions/gate-env) stops
# such a machine in seconds, naming each missing entry and its marker; on a
# current generation a missing job_built entry stays a warning (the entry is
# younger than the image). Nothing is built in either case.
WARM=$HERE/../env/gate-warm-check.sh
SL=$T/stale-layout
mkdir -p "$SL/ready"; : > "$SL/ready/done"
stale() { # [ARG...]: sets out, rc, took
  local t0=$SECONDS
  out=$(env -u CCFARM_DEPS_DIR -u GITHUB_STEP_SUMMARY CONNECTED_DEPS_DIR="$SL" \
    DEPS_TOML="$HERE/../testdata/deps/stale-image.toml" timeout 300 "$WARM" "$@" 2>&1)
  rc=$? took=$((SECONDS - t0))
}
stale --generations "c0ffee1 c0ffee0"
[ "$rc" -eq 1 ] && ok "stale image, no generation recorded: exit 1" || bad "stale image, no generation: rc $rc: $out"
[ "$took" -lt 60 ] && ok "stale image: the verdict within a minute (${took} s)" || bad "stale image: took ${took} s"
check "stale image names SLOW_QEMU and its marker" "::error title=stale gate image::SLOW_QEMU is missing: expected $SL/slow-qemu/bin/qemu" "$out"
check "stale image names SLOW_CTS and its marker" "::error title=stale gate image::SLOW_CTS is missing: expected $SL/slow-cts/done" "$out"
check "stale image says the machine records no generation" "no generation ($SL/.gate-generation is missing)" "$out"
check "stale image names the current generations" "jobs ran on c0ffee1 c0ffee0" "$out"
absent "stale image names no entry that is present" "READY" "$out"
absent "stale image is no warning" "::warning" "$out"
printf 'deadbee\n' > "$SL/.gate-generation"
stale --generations "c0ffee1 c0ffee0"
[ "$rc" -eq 1 ] && ok "stale image, an old generation: exit 1" || bad "stale image, an old generation: rc $rc: $out"
check "stale image names the old generation" "this machine's image has generation deadbee" "$out"
printf 'c0ffee0\n' > "$SL/.gate-generation"
stale --generations "c0ffee1 c0ffee0"
[ "$rc" -eq 0 ] && ok "a current generation: exit 0 (the entries are younger than the image)" || bad "a current generation: rc $rc: $out"
check "a current generation: a warning names SLOW_QEMU" "::warning title=gate image older than its entries::SLOW_QEMU is missing" "$out"
absent "a current generation: no error" "::error" "$out"
stale --generations ""
[ "$rc" -eq 0 ] && ok "generations unknown: exit 0" || bad "generations unknown: rc $rc: $out"
check "generations unknown: a warning says so" "::warning title=gate image generation unknown::" "$out"
[ ! -e "$SL/built-slow-qemu" ] && [ ! -e "$SL/built-slow-cts" ] && ok "stale image: nothing was built" || bad "stale image: a build ran"
# Until the last two green image jobs ran a tree that stamps, a current image
# records no generation: gate_generations.py names none and nothing is judged
# (pull request #32668 stopped its own run on every machine without this).
GG=$HERE/../env/gate_generations.py
# (every check line runs: a commit a shallow clone lacks reads as the answer)
pre=$(git -C "$HERE" log -1 --format=%H f930f45b10f1 2>/dev/null) || pre=
if [ -n "$pre" ]; then
  out=$(python3 -I "$GG" --stamps "$pre" 2>&1) && out="exit 0: $out"
else
  out="f930f45b10f1 predates the generation stamp (not in this clone)"
fi
check "a commit before the stamp is no generation" "predates the generation stamp" "$out"
out=$(python3 -I "$GG" --stamps 0000000000000000000000000000000000000000 2>&1) && out="exit 0: $out"
check "a commit not in the clone is no generation" "predates the generation stamp" "$out"
if git -C "$HERE" cat-file -e HEAD:tools/env/gate_generations.py 2>/dev/null; then
  out=$(python3 -I "$GG" --stamps HEAD 2>&1) && out="exit 0" || out="exit 1: $out"
else
  out="exit 0" # the change is not committed yet: HEAD is its base
fi
check "this tree stamps its image" "exit 0" "$out"
# the image job's warm check, on a warm layout, records its generation
mkdir -p "$SL/slow-qemu/bin" "$SL/slow-cts"; : > "$SL/slow-qemu/bin/qemu"; : > "$SL/slow-cts/done"
stale --stamp c0ffee2
[ "$rc" -eq 0 ] && ok "--stamp on a warm layout: exit 0" || bad "--stamp: rc $rc: $out"
defs=$(sha256sum "$HERE/../testdata/deps/stale-image.toml" | cut -d' ' -f1)
[ "$(cat "$SL/.gate-generation")" = "c0ffee2 deps.toml=$defs" ] && ok "--stamp writes the generation and the definitions' hash into the layout" || bad "--stamp wrote: $(cat "$SL/.gate-generation")"
rm "$SL/slow-cts/done"; printf 'c0ffee0\n' > "$SL/.gate-generation"
stale --stamp c0ffee3
[ "$(cat "$SL/.gate-generation")" = c0ffee0 ] && ok "--stamp leaves a layout that is not warm unstamped" || bad "--stamp stamped a layout with an entry missing"
# The environment step as .github/actions/gate-env runs it: the generations
# from the API (gate_generations.py, here a local server standing for it with
# two green image jobs of this tree's commit), then the warm check with them.
# SLOW_CTS (job_built) is missing in each case.
head=$(git -C "$HERE" rev-parse HEAD)
python3 -I - "$T/api-port" "$head" <<'PY' &
import http.server, json, sys
head = sys.argv[2]
runs = [{"id": 1, "event": "schedule", "head_sha": head},
        {"id": 2, "event": "pull_request", "head_sha": "0" * 40},
        {"id": 3, "event": "push", "head_sha": head}]
class H(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if "/actions/workflows/gate.yml/runs" in self.path:
            body = {"workflow_runs": runs}
        elif "/actions/runs/" in self.path:
            body = {"jobs": [{"name": "check", "conclusion": "skipped"},
                             {"name": "image", "conclusion": "success"}]}
        else:
            self.send_error(404); return
        data = json.dumps(body).encode()
        self.send_response(200); self.send_header("Content-Length", str(len(data)))
        self.end_headers(); self.wfile.write(data)
    def log_message(self, *a): pass
s = http.server.HTTPServer(("127.0.0.1", 0), H)
open(sys.argv[1] + ".tmp", "w").write(str(s.server_address[1]))
__import__("os").rename(sys.argv[1] + ".tmp", sys.argv[1])
s.serve_forever()
PY
api_pid=$!
for _ in $(seq 50); do [ -s "$T/api-port" ] && break; sleep 0.1; done
envstep() { # API_URL: the action's two lines; sets gens, out, rc
  gens=$(GITHUB_API_URL=$1 GITHUB_REPOSITORY=o/r GITHUB_TOKEN=fixture python3 -I "$GG" 2>"$T/gg.err") || gens=
  stale --generations "$gens"
  out="$(cat "$T/gg.err")
$out"
}
api=http://127.0.0.1:$(cat "$T/api-port" 2>/dev/null)
printf '%s deps.toml=%s\n' "$head" "$defs" > "$SL/.gate-generation"
envstep "$api"
[ "$gens" = "$(printf '%s\n%s' "$head" "$head")" ] && ok "the API's last two green image jobs are the generations" || bad "generations from the API: '$gens': $out"
[ "$rc" -eq 0 ] && ok "stamp matches a generation: exit 0" || bad "stamp matches: rc $rc: $out"
check "stamp matches: the stamp line names it current" "image stamp: $head deps.toml=$defs; the last green image jobs ran on $head $head: current" "$out"
check "stamp matches: the missing job-built entry is a warning" "::warning title=gate image older than its entries::SLOW_CTS is missing" "$out"
absent "stamp matches: no error" "::error" "$out"
printf 'deadbee deps.toml=%s\n' "$defs" > "$SL/.gate-generation"
envstep "$api"
[ "$rc" -eq 1 ] && ok "stamp stale: exit 1" || bad "stamp stale: rc $rc: $out"
check "stamp stale: names the stamp found and the ones expected" "this machine's image has generation deadbee deps.toml=$defs, the last green image jobs ran on $head $head" "$out"
check "stamp stale: names the missing entry" "::error title=stale gate image::SLOW_CTS is missing" "$out"
rm "$SL/.gate-generation"
envstep "$api"
[ "$rc" -eq 1 ] && ok "stamp missing: exit 1" || bad "stamp missing: rc $rc: $out"
check "stamp missing: says so and names the ones expected" "no generation ($SL/.gate-generation is missing), the last green image jobs ran on $head $head" "$out"
kill "$api_pid" 2>/dev/null; wait "$api_pid" 2>/dev/null
# the API unreachable (the server is gone): a warning, the warm check goes on
envstep "$api"
[ -z "$gens" ] && ok "API unreachable: no generations" || bad "API unreachable: generations '$gens'"
check "API unreachable: gate_generations.py says it cannot read the image jobs" "gate_generations: cannot read the image jobs of gate.yml" "$out"
[ "$rc" -eq 0 ] && ok "API unreachable: the warm check does not fail" || bad "API unreachable: rc $rc: $out"
check "API unreachable: a warning says the generation is not checked" "::warning title=gate image generation unknown::" "$out"
check "API unreachable: the stamp line says nothing is judged" "image stamp: none ($SL/.gate-generation is missing); the last green image jobs ran on (unknown): not judged" "$out"
[ ! -e "$SL/built-slow-cts" ] && ok "the environment-step cases built nothing" || bad "an environment-step case ran a build"

echo
checks_end || fail=$((fail + 1))
if [ "$fail" -eq 0 ]; then
  echo "== deps-selftest: all checks passed"
else
  echo "== deps-selftest: $fail check(s) FAILED" >&2
fi
[ "$fail" -eq 0 ]
