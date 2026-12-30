#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Pins setup-gate-host.sh --check's lines for the Pi 5 rows' inputs: aarch64
# gcc, dtc, V3D_SHC, MESA_V3D_TREE's libraries and ZEPHYR_SDK_INSTALL_DIR,
# present and missing, with a fake PATH and environment. Nothing is installed; only --check runs.
set -u
# The host's locale must not reach the checked children: with LC_ALL naming
# a locale the host has not installed, every bash child prints a setlocale
# warning into the output the checks compare (the same family as the glmark2
# selftests' LC_ALL=C). The locale checks below name their own LC_ALL, so
# they are unaffected.
export LC_ALL=C LANG=C
cd "$(dirname "$0")/.." || exit 2
t=$(mktemp -d) || exit 2
trap 'rm -rf "$t"' EXIT
fails=0
checks=0
real=$(command -v bash)
mkdir -p "$t/full" "$t/hide" "$t/sdk/aarch64-zephyr-elf/bin" "$t/sdk0"
for n in aarch64-linux-gnu-gcc dtc; do
  printf '#!/bin/sh\necho "%s fake 1.0"\n' "$n" >"$t/full/$n"
  # a failing stub hides a host tool of the same name
  printf '#!/bin/sh\nexit 127\n' >"$t/hide/$n"
  chmod +x "$t/full/$n" "$t/hide/$n"
done
printf '#!/bin/sh\nexit 0\n' >"$t/sdk/aarch64-zephyr-elf/bin/aarch64-zephyr-elf-gcc"
printf '#!/bin/sh\nexit 0\n' >"$t/shc"
chmod +x "$t/sdk/aarch64-zephyr-elf/bin/aarch64-zephyr-elf-gcc" "$t/shc"
# The host's GATE_FULL_RUN and disk minimums must not reach the checked
# children either: with GATE_FULL_RUN=1 in the runner's environment the warn
# cases below read missing. A case that wants one names it.
run() { # <pathdir> [VAR=val...]
  local d=$1
  shift
  env -u ZEPHYR_SDK_INSTALL_DIR -u V3D_SHC -u MESA_V3D_TREE -u MESA_ETNA_TREE \
    -u RUNNER_WORKSPACE -u GATE_FULL_RUN -u YAKOGL_GATE_MIN_FREE_GB -u GATE_MIN_FREE_GB PATH="$d:$PATH" "$@" \
    "$real" tools/setup-gate-host.sh --check 2>&1
}
want() { # <desc> <regex> <output>
  checks=$((checks + 1))
  if ! grep -Eq "$2" <<<"$3"; then
    echo "FAIL $1: no line matching $2"
    fails=$((fails + 1))
  fi
}
ok=$(run "$t/full" ZEPHYR_SDK_INSTALL_DIR="$t/sdk" V3D_SHC="$t/shc")
want "gcc present" '^ok +aarch64-linux-gnu-gcc ' "$ok"
want "dtc present" '^ok +dtc ' "$ok"
want "sdk present" '^ok +ZEPHYR_SDK_INSTALL_DIR ' "$ok"
want "shc present" '^ok +V3D_SHC ' "$ok"
mi=$(run "$t/hide")
want "gcc missing names package" '^warn +aarch64-linux-gnu-gcc +missing: .*.*gcc-aarch64-linux-gnu' "$mi"
want "dtc missing names package" '^missing +dtc .*device-tree-compiler' "$mi"
want "sdk unset" '^warn +ZEPHYR_SDK_INSTALL_DIR +missing: .*not set' "$mi"
want "shc missing" '^warn +V3D_SHC +missing: .*tools/v3d/README.md' "$mi"
mi2=$(run "$t/hide" ZEPHYR_SDK_INSTALL_DIR="$t/sdk0" V3D_SHC="$t/nonexistent")
want "sdk without gcc" '^warn +ZEPHYR_SDK_INSTALL_DIR +missing: .*no aarch64-zephyr-elf-gcc' "$mi2"
want "shc not executable" '^warn +V3D_SHC +missing: ' "$mi2"
mkdir -p "$t/tree/build-v3d/src/broadcom"
cp "$t/shc" "$t/tree/build-v3d/src/broadcom/v3d_shc"
tr=$(run "$t/hide" MESA_V3D_TREE="$t/tree")
want "shc via MESA_V3D_TREE" '^ok +V3D_SHC .*v3d_shc' "$tr"
# a built tree without libbroadcom_cle.a: a warn line that says missing and
# names the library and its ninja command (never ok, never counted unless
# GATE_FULL_RUN=1); with every library, ok; unset MESA_V3D_TREE, no line
want "tree without cle" '^warn +MESA_V3D_TREE_libs +missing:.* src/broadcom/cle/libbroadcom_cle.a .*ninja -C .*/build-v3d .*src/broadcom/cle/libbroadcom_cle.a' "$tr"
checks=$((checks + 1))
if grep -Eq '^(ok|missing) +MESA_V3D_TREE_libs' <<<"$tr"; then echo "FAIL tree without cle reported ok or counted"; fails=$((fails + 1)); fi
trf=$(run "$t/hide" MESA_V3D_TREE="$t/tree" GATE_FULL_RUN=1)
want "tree without cle, GATE_FULL_RUN=1 is missing" '^missing +MESA_V3D_TREE_libs +missing:.*libbroadcom_cle.a' "$trf"
mkdir -p "$t/tree/build-v3d/src/broadcom/cle" "$t/tree/build-v3d/src/util"
for l in src/broadcom/libbroadcom_v3d.a src/broadcom/libv3d_neon.a src/util/libmesa_util.a; do : >"$t/tree/build-v3d/$l"; done
tr1=$(run "$t/hide" MESA_V3D_TREE="$t/tree")
want "tree lacking only cle names only cle" '^warn +MESA_V3D_TREE_libs +missing: src/broadcom/cle/libbroadcom_cle.a in ' "$tr1"
: >"$t/tree/build-v3d/src/broadcom/cle/libbroadcom_cle.a"
tr2=$(run "$t/hide" MESA_V3D_TREE="$t/tree")
want "tree with every library" '^ok +MESA_V3D_TREE_libs ' "$tr2"
checks=$((checks + 1))
if grep -Eq 'MESA_V3D_TREE_libs' <<<"$mi"; then echo "FAIL unset MESA_V3D_TREE printed a libs line"; fails=$((fails + 1)); fi
e0=$(run "$t/hide")
want "etna unset is a gap" '^warn +MESA_ETNA_TREE +missing: unset: .*mesa-etna-build.sh' "$e0"
checks=$((checks + 1))
if grep -Eq '^ok +MESA_ETNA_TREE' <<<"$e0"; then echo "FAIL etna unset reported ok"; fails=$((fails + 1)); fi
mkdir -p "$t/etna/mesa-26.2.1"
e1=$(run "$t/hide" MESA_ETNA_TREE="$t/etna/mesa-26.2.1")
want "etna incomplete is a gap" '^warn +MESA_ETNA_TREE +missing: .*not a complete tree.*gap: MESA_ETNA_TREE' "$e1"
checks=$((checks + 1))
if grep -Eq '^ok +MESA_ETNA_TREE' <<<"$e1"; then echo "FAIL etna incomplete reported ok"; fails=$((fails + 1)); fi
# DEQP_STAGE1: check.sh's place for it (the variable, else the layout's), a
# gap line with the build command without the gles2 package, ok with it.
ds0=$(run "$t/hide" DEQP_STAGE1= CONNECTED_DEPS_DIR="$t/deps")
want "stage 1 unset and not in the layout is a gap" "^warn +DEQP_STAGE1 +missing: $t/deps/deqp-stage1-imx8mp has no .*gap.*--build --board imx8mp DEQP_STAGE1" "$ds0"
mkdir -p "$t/deps/deqp-stage1-imx8mp/build/modules/gles2"
: >"$t/deps/deqp-stage1-imx8mp/build/modules/gles2/libdeqp-gles2-package.a"
ds1=$(run "$t/hide" DEQP_STAGE1= CONNECTED_DEPS_DIR="$t/deps")
want "stage 1 in the layout" "^ok +DEQP_STAGE1 +$t/deps/deqp-stage1-imx8mp\$" "$ds1"
ds2=$(run "$t/hide" DEQP_STAGE1="$t/none" CONNECTED_DEPS_DIR="$t/deps")
want "a stage 1 named wrongly is a gap, not the layout's" "^warn +DEQP_STAGE1 +missing: $t/none has no " "$ds2"
# an uninstalled locale in LC_ALL, else LC_CTYPE, else LANG is a missing
# line naming the variable and the fix; C, C.* and an installed name are
# silent. A fake locale command on the PATH makes the installed list the
# same on every host.
mkdir -p "$t/loc"
printf '#!/bin/sh\nprintf "C\\nC.utf8\\nPOSIX\\nen_US.utf8\\n"\n' >"$t/loc/locale"
chmod +x "$t/loc/locale"
lc0=$(run "$t/loc" LC_ALL=C)
checks=$((checks + 1))
if grep -Eq '^[a-z]+ +locale ' <<<"$lc0"; then echo "FAIL LC_ALL=C reported a locale line"; fails=$((fails + 1)); fi
lc1=$(run "$t/loc" LC_ALL=C.UTF-8)
checks=$((checks + 1))
if grep -Eq '^[a-z]+ +locale ' <<<"$lc1"; then echo "FAIL LC_ALL=C.UTF-8 reported a locale line"; fails=$((fails + 1)); fi
lc2=$(run "$t/loc" LC_ALL=xx_YY.UTF-8)
want "uninstalled LC_ALL" '^missing +locale +LC_ALL=xx_YY.UTF-8 .*export LC_ALL=C.*install the locale' "$lc2"
lc3=$(run "$t/loc" LC_ALL=EN_us.UTF-8)
want "installed locale, case and utf8 spelling" '^ok +locale +LC_ALL=EN_us.UTF-8' "$lc3"
lc4=$(run "$t/loc" LC_ALL= LC_CTYPE= LANG=xx_YY.UTF-8)
want "uninstalled LANG" '^missing +locale +LANG=xx_YY.UTF-8 ' "$lc4"
lc5=$(run "$t/loc" LC_ALL= LC_CTYPE=xx_YY.UTF-8 LANG=en_US.utf8)
want "LC_CTYPE before LANG" '^missing +locale +LC_CTYPE=xx_YY.UTF-8 ' "$lc5"
# free-disk threshold: one figure for gate-disk and disk (docs/ci.md 3.7, 3.8)
dk0=$(run "$t/full" YAKOGL_CHECK_PRUNE=)
want "disk: the one default, 40 GB" '^[a-z]+ +disk +.*need 40 GB|^[a-z]+ +disk +.*needs about 40 GB' "$dk0"
want "gate-disk: the same default" '^[a-z]+ +gate-disk +.*needs? 40 GB' "$dk0"
dk1=$(run "$t/full" YAKOGL_CHECK_PRUNE=1)
want "disk: pruning changes no figure" '^[a-z]+ +disk +.*need(s about)? 40 GB' "$dk1"
dk2=$(run "$t/full" YAKOGL_GATE_MIN_FREE_GB=99999999)
want "disk: explicit figure, missing" '^missing +disk +.*99999999 GB' "$dk2"
want "gate-disk: explicit figure, missing" '^missing +gate-disk +.*99999999 GB' "$dk2"
dk3=$(run "$t/full" GATE_MIN_FREE_GB=99999999 GATE_FULL_RUN=1)
want "gate-disk: alias GATE_MIN_FREE_GB" '^missing +gate-disk +.*99999999 GB' "$dk3"
# the Zephyr SDK supplies the aarch64 compiler: no gcc warning
sd=$(run "$t/hide" ZEPHYR_SDK_INSTALL_DIR="$t/sdk")
want "sdk's compiler, no aarch64-linux-gnu-gcc warning" '^ok +aarch64-linux-gnu-gcc +not on PATH, not needed' "$sd"
checks=$((checks + 1))
if grep -Eq '^warn +aarch64-linux-gnu-gcc' <<<"$sd"; then echo "FAIL sdk set: gcc warning"; fails=$((fails + 1)); fi
# CI runner on the target's filesystem (docs/ci.md 3.8)
mkdir -p "$t/rh/actions-runner/_work" "$t/rtarget"
rn1=$(run "$t/full" HOME="$t/rh" CARGO_TARGET_DIR="$t/rh/tgt")
want "runner on the target filesystem is named" '^warn +runner-fs +a CI runner work tree is on the filesystem' "$rn1"
rn2=$(run "$t/full" HOME="$t/rh" CARGO_TARGET_DIR="$t/rh/tgt" GATE_FULL_RUN=1)
want "runner on the target filesystem, GATE_FULL_RUN=1 is missing" '^missing +runner-fs ' "$rn2"
rn3=$(run "$t/full" HOME="$t/nohome" CARGO_TARGET_DIR="$t/rtarget")
want "no runner is ok" '^ok +runner-fs ' "$rn3"
# mtools and dosfstools for the rpi5 boot-partition row: a PATH without
# mcopy, mdir and mkfs.vfat names each missing with its package; stubs of them
# are ok. The PATH is a farm of symlinks to every other command of the host.
mkdir -p "$t/nofat" "$t/fat"
for d in $(tr ':' ' ' <<<"$PATH"); do
  for f in "$d"/*; do
    [ -x "$f" ] && [ -f "$f" ] || continue
    case ${f##*/} in mcopy | mdir | mkfs.vfat) continue ;; esac
    ln -sf "$f" "$t/nofat/${f##*/}" 2>/dev/null
  done
done
for n in mcopy mdir mkfs.vfat; do
  printf '#!/bin/sh\nexit 0\n' >"$t/fat/$n"
  chmod +x "$t/fat/$n"
done
fm=$(env -u ZEPHYR_SDK_INSTALL_DIR PATH="$t/nofat" "$real" tools/setup-gate-host.sh --check 2>&1)
fmrc=$?
want "mcopy missing names mtools" '^missing +mcopy .*package mtools.*boot-partition' "$fm"
want "mdir missing names mtools" '^missing +mdir .*package mtools' "$fm"
want "mkfs.vfat missing names dosfstools" '^missing +mkfs.vfat .*package dosfstools' "$fm"
checks=$((checks + 1))
if [ "$fmrc" -eq 0 ]; then echo "FAIL missing mtools: --check exited 0"; fails=$((fails + 1)); fi
fk=$(env PATH="$t/fat:$t/nofat" "$real" tools/setup-gate-host.sh --check 2>&1)
want "stub mcopy ok" '^ok +mcopy ' "$fk"
want "stub mkfs.vfat ok" '^ok +mkfs.vfat ' "$fk"
checks=$((checks + 1))
if grep -Eq '^missing +(mcopy|mdir|mkfs.vfat) ' <<<"$fk"; then echo "FAIL stub mtools reported missing"; fails=$((fails + 1)); fi
echo "setup-gate-host_selftest: $((checks - fails))/$checks ok"
[ "$fails" -eq 0 ]
