#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# setup-gate-host.sh -- check and prepare the toolchain tools/check.sh needs,
# so the gate can run on any machine, not only the one that happens to have
# the tools.
#
#   tools/setup-gate-host.sh --check
#     Print one "ok" or "missing" line per tool. Exit 0 only when all are ok.
#
#   tools/setup-gate-host.sh --install-packages
#     The distro packages alone: the gate's own list and the packages of
#     every tools/cts/deps.toml entry (`deps-env.sh --packages`). Nothing
#     runs when every package is installed; otherwise the missing ones are
#     installed through passwordless sudo on apt systems, and the owner
#     command is printed (exit 1) where that is not possible. The gate job
#     (.github/workflows/gate.yml) runs this before its host check, so a
#     package that joins deps.toml reaches the runners before the gate image
#     is built again.
#
#   tools/setup-gate-host.sh --install
#     Add what rustup can add (clippy, rustfmt, the aarch64-unknown-none,
#     aarch64-unknown-none-softfloat and aarch64-unknown-linux-gnu targets on
#     every toolchain the gate runs under, see gate_toolchains):
#     user-space, idempotent, always safe. Install distro packages
#     only when passwordless sudo works (sudo -n true): on apt systems run
#     it, on Gentoo-like systems print the emerge equivalents instead. When
#     sudo is not available, print the exact owner command and fall back to
#     what is already on disk: a versioned or slotted clang
#     (/usr/lib/llvm-*/bin/clang, /usr/lib/llvm/*/bin/clang, clang-*) and an
#     existing libclang.so* for LIBCLANG_PATH. Values found are printed,
#     never applied: the script exports nothing into your shell and never
#     edits an rc file. It also prints, without applying it, the
#     CC_aarch64_unknown_none value for the C compiler build.rs would use for
#     the aarch64 rows.
#
# Idempotent and non-destructive: it only adds rustup components, rustup
# targets and distro packages; it removes nothing, overwrites no
# configuration, writes no file, and re-running it changes nothing.
#
# The tools are the ones tools/check.sh needs that rustup or a distro package
# can supply, and the distro packages that building the dependency entries of
# tools/cts/deps.toml needs (the same list: `tools/cts/deps-env.sh --packages
# apt`). The heavy per-machine workspaces themselves (ZEPHYR_WS with west and
# the Zephyr SDK, HAL_NXP_DIR, PCO_SHC with GLSL2USC_CACHE, MESA_PAN_TREE,
# MESA_V3D_TREE, MESA_ETNA_TREE) are out of scope here: they are workspaces, not packages. `tools/cts/deps-env.sh --build-missing`
# makes them, after this script has installed the packages. --check still
# reports the MALI_CSFFW firmware file (check.sh's gpu::mali row gaps without
# it); --install only prints the command that fetches it, as that is a
# download, not a package. --check also reports whether
# driver/src/fw/pvr_fw_blob.h is there (the AM62P image rows gap without it;
# it is never fetched or committed; --install copies it from the layout, see below)
# and a CC_aarch64_unknown_none that names no executable. --check also
# reports the first of LC_ALL, LC_CTYPE, LANG that is set and names no
# locale the host has installed (compared case-insensitively, utf8 and
# UTF-8 the same, against `locale -a`) as missing, with the fix: export
# LC_ALL=C, or install the locale. C, POSIX and a C.* name need no
# installation, an unset or empty value names nothing, and a host without
# a locale command reports nothing. (With an uninstalled locale, nine
# tools rows of tools/check.sh fail on their bash children's setlocale
# warning; LC_ALL=C passes them, and CONTRIBUTING.md's --check section
# says the same.) --check also
# reports GLMARK2_SRC (check.sh's glmark2 corpus row gaps unless it names a
# glmark2 tree at the commit tools/hostharness/glmark2/run.sh pins, tested
# the way run.sh tests it: a git checkout at the pin without local changes,
# or the GitHub archive directory glmark2-<pin>); --install only prints the
# commands that fetch it. --check also reports DEQP_GLES3_TEST_DIR (the dEQP
# shader tree es3_shaderc_corpus reads: unset skips it, a bad path fails it).
# --check also reports the cargo target directory, the free space of its
# filesystem and CARGO_INCREMENTAL, as "warn" lines (never counted as missing,
# so the CI gate job's --check step is unaffected) with the remedy. With
# GATE_FULL_RUN=1 (a host about to run a full tools/check.sh) a short disk, a
# target under /tmp or CARGO_INCREMENTAL not 0 is "missing" instead.
# YAKOGL_GATE_MIN_FREE_GB (default GATE_DEFAULT_MIN_FREE_GB, see its comment;
# GATE_MIN_FREE_GB is an alias) sets the free space a full run needs. See
# docs/ci.md 3.7.
# --check also reports a HAL_NXP_DIR, ZEPHYR_WS or PCO_SHC that is set: unset
# is ok (tools/cts/deps-env.sh --present supplies the layout), but a set value
# overrides the layout and must hold the marker deps.toml gives for that entry
# (zephyr/module.yml, .west/config, an executable pco_shc); a stale one is
# `missing` (it made rows fail or gap in earlier walks). The same for
# DEQP_GLES2_TEST_DIR and DEQP_ES2_PROGRAMS, the dEQP-GLES2 corpora of
# check.sh's V3D 7.1 corpus rows (shaderc71_es2_corpus,
# shaderc71_deqp_programs): unset, the layout supplies them (each row is a
# gap without its corpus); set, the value must hold the entry's marker
# (a .test file of the library, the harvest's index.tsv).
# --check also reports the Mesa libraries the v3d rows link from a
# MESA_V3D_TREE's build-v3d (libbroadcom_cle.a among them, which the v3d_shc
# target does not build): a `warn` line saying missing with the ninja command,
# `missing` with GATE_FULL_RUN=1; nothing when MESA_V3D_TREE is unset.
# --check also reports MESA_ETNA_TREE (the ST Vivante gate rows' Mesa 26.2.1
# etna tree, issues #7, #1281): ok only when tools/vivante/mesa-etna-build.sh
# --check accepts it, else a `warn` gap line with the build hint, never ok.
# --check also reports DEQP_STAGE1 (the imx8m_nano_evk deqp image row's dEQP
# stage 1), looked for where check.sh looks: a `warn` gap line with the build
# command when it is not built. Not counted as missing: it is a board's entry
# of deps.toml, which the gate job does not build and does not refuse.
# --check also reports the rustup target aarch64-unknown-linux-gnu (check.sh's
# "clippy yakogl-mali-panthor (aarch64-unknown-linux-gnu)" row gaps without it
# on the toolchain the gate runs under; the same per-toolchain rule as
# aarch64-unknown-none applies, and --install adds it on those toolchains).
# --check also reports PCO_SPM_LOAD_CAPTURE,
# the capture_spm_load of PCO_SHC's Mesa build (check.sh's "gen
# tools/pco_shc/spm_load == gen_spm_load.py capture" row gaps without it):
# looked for in check.sh's order, only when PCO_SHC names an executable (the
# row's own condition; PCO_SHC itself is one of the workspaces above, out of
# scope here), and --install only prints the build that makes it.
#
# --install also makes the dependency entries (the gate's workspaces
# included) and prints the gate's environment:
#   - after the packages, `tools/cts/deps-env.sh --build-missing` makes every
#     entry that is absent from the layout directory ($CONNECTED_DEPS_DIR, else
#     deps-env.sh --layout): ZEPHYR_WS, HAL_NXP_DIR, PCO_SHC,
#     PCO_SPM_LOAD_CAPTURE, MESA_PAN_TREE, GLMARK2_SRC, DEQP_GLES3_TEST_DIR,
#     MALI_CSFFW, ... Present entries are never touched; the builds are
#     deps-env.sh's, none is repeated here. It can take hours on a cold host.
#     `--install --no-deps` skips it.
#   - driver/src/fw/pvr_fw_blob.h (gitignored) is copied from the layout's
#     pvr_fw_blob.h when that exists and the header is absent. The blob cannot
#     be fetched or made here (the board's firmware): without it, --install
#     says to copy it into the layout, and --check keeps reporting it missing.
#   - the gate's environment is written to <layout>/gate-env.sh and printed:
#     deps-env.sh's NAME=value lines as exports (check.sh reads only the
#     environment), an `unset` for a CC_aarch64_unknown_none that names no
#     executable, and an `unset` of a MESA_V3D_TREE without build-v3d.
#     `tools/setup-gate-host.sh --env` prints just those lines, to eval:
#       eval "$(tools/setup-gate-host.sh --env)"
#     --install applies them to its own final check, never to your shell.
set -u

PROG=${0##*/}

usage() {
  cat <<EOF
usage: $PROG --check | --install-packages | --install [--no-deps] | --env

  --check    print one ok/missing line per tool; exit non-zero if any is missing
  --install-packages
             the distro packages only (the gate's and deps.toml's), the missing
             ones through passwordless sudo on apt; exit 1 when some stay missing
  --install  add rustup components and targets; install distro packages only
             through passwordless sudo (sudo -n); print owner commands and
             user-space fallback values otherwise. Then make the missing
             dependency entries (deps-env.sh --build-missing; --no-deps skips
             it), copy the layout's pvr_fw_blob.h in, and write and print the
             gate's exports (<layout>/gate-env.sh). Never edits an rc file.
  --env      print the gate's exports as eval-able shell and nothing else
EOF
}

# ---------------------------------------------------------------------------
# checks: one line per tool, "ok <name> [detail]" or "missing <name> [detail]"
# ---------------------------------------------------------------------------

missing_count=0

line() {
  local status=$1 name=$2
  shift 2
  if [ "$status" = missing ]; then
    missing_count=$((missing_count + 1))
  fi
  if [ "$#" -gt 0 ]; then
    printf '%-7s %-38s %s\n' "$status" "$name" "$*"
  else
    printf '%-7s %s\n' "$status" "$name"
  fi
}

check_cargo() {
  local out ver
  out=$(cargo --version 2>/dev/null) || {
    line missing cargo "not on PATH (install rustup)"
    return
  }
  ver=${out#cargo }
  ver=${ver%% *}
  if [ "$(printf '%s\n1.88\n' "$ver" | sort -V | head -n 1)" = "1.88" ]; then
    line ok cargo "$out"
  else
    line missing cargo "$out is older than 1.88 (Cargo.toml rust-version)"
  fi
}

# A rustup target lives per toolchain. The gate runs under the toolchain in
# effect (RUSTUP_TOOLCHAIN, else the default), and on the farm that is the
# nightly connected's settings for the project name; check.sh's softfloat row also calls
# `cargo +nightly`. A target added only to the default toolchain is "missing"
# the moment the gate runs under nightly (runner A, 2026-10-10). So every target
# is checked and added on the toolchain in effect and on nightly, when one is
# installed.
gate_toolchains() {
  local active
  active=$(rustup show active-toolchain 2>/dev/null | head -1 | cut -d' ' -f1)
  [ -n "$active" ] && echo "$active"
  case $active in
    nightly*) ;;
    *) rustup toolchain list 2>/dev/null | grep -m1 -o '^nightly[^ ]*' ;;
  esac
}

target_installed() { # <target> <toolchain>
  rustup target list --installed --toolchain "$2" 2>/dev/null | grep -qx "$1"
}

check_rustup_target() {
  local t=$1 tc
  if ! command -v rustup >/dev/null 2>&1; then
    line missing "rustup-target-$t" "rustup is not installed"
    return
  fi
  for tc in $(gate_toolchains); do
    if target_installed "$t" "$tc"; then
      line ok "rustup-target-$t" "$tc"
    else
      line missing "rustup-target-$t" "rustup target add --toolchain $tc $t"
    fi
  done
}

# check.sh accepts a nightly with rust-src in place of the installed target
# (drivers_softfloat_check), so accept it here too.
check_softfloat_target() {
  local t=aarch64-unknown-none-softfloat tc sysroot
  if ! command -v rustup >/dev/null 2>&1; then
    line missing "rustup-target-$t" "rustup is not installed"
    return
  fi
  sysroot=$(rustc +nightly --print sysroot 2>/dev/null) || sysroot=
  for tc in $(gate_toolchains); do
    if target_installed "$t" "$tc"; then
      line ok "rustup-target-$t" "$tc"
    elif [ -n "$sysroot" ] && [ -d "$sysroot/lib/rustlib/src/rust/library/core" ]; then
      line ok "rustup-target-$t" "$tc: target not installed; a nightly with rust-src covers the row"
    else
      line missing "rustup-target-$t" "rustup target add --toolchain $tc $t (or a nightly with rust-src)"
    fi
  done
}

check_clippy() {
  local out
  out=$(cargo clippy --version 2>/dev/null) || {
    line missing clippy "rustup component add clippy"
    return
  }
  line ok clippy "${out%%$'\n'*}"
}

check_rustfmt() {
  local out
  out=$(cargo fmt --version 2>/dev/null) || {
    line missing rustfmt "rustup component add rustfmt"
    return
  }
  line ok rustfmt "${out%%$'\n'*}"
}

check_cc() {
  local out
  out=$(cc --version 2>/dev/null) || {
    line missing cc "no host C compiler named cc (distro gcc or clang)"
    return
  }
  line ok cc "${out%%$'\n'*}"
}

# The C compiler build.rs uses for the aarch64-unknown-none C wrappers:
# CC_<target>, CC_<target with underscores>, TARGET_CC, else plain clang
# (build.rs freestanding()). Prints the compiler on success.
env_cc() {
  local v p
  for v in CC_aarch64_unknown_none CC_aarch64-unknown-none TARGET_CC; do
    # printenv, not ${!v}: CC_aarch64-unknown-none has a hyphen, which bash
    # indirect expansion cannot name (build.rs and cmake can still set it).
    p=$(printenv "$v" 2>/dev/null) || continue
    [ -n "$p" ] || continue
    p=${p%% *}
    if command -v "$p" >/dev/null 2>&1; then
      printf '%s' "$p"
      return 0
    fi
  done
  return 1
}

check_clang() {
  local p out
  if p=$(env_cc); then
    line ok clang "build.rs uses $p (named by the environment)"
    return
  fi
  out=$(clang --version 2>/dev/null) || {
    line missing clang "no clang on PATH and no CC_aarch64_unknown_none / CC_aarch64-unknown-none / TARGET_CC"
    return
  }
  line ok clang "${out%%$'\n'*}"
}

# bindgen loads libclang at run time through clang-sys, and the probe is
# clang-sys's own search (1.9.1 build/common.rs search_libclang_directories):
# LIBCLANG_PATH alone when set, else `llvm-config --prefix` bin/lib/lib64,
# LD_LIBRARY_PATH, LIBRARY_PATH and the /usr/local and /usr lib directories,
# for libclang.so, libclang-*.so, libclang.so.* and libclang-*.so.* (Ubuntu
# ships only the versioned libclang-<N>.so; libclang-cpp is excluded).
# The libclang check of connected's settings for the project is the same
# code. find_library("clang") was not: it misses the versioned names and
# called runner B missing while bindgen ran there (2026-10-10).
probe_libclang() {
  python3 -c 'import glob,os,shutil,subprocess,sys; names=("libclang.so","libclang-*.so","libclang.so.*","libclang-*.so.*"); hit=lambda d: [p for n in names for p in sorted(glob.glob(os.path.join(d,n))) if "-cpp." not in os.path.basename(p)]; lp=os.environ.get("LIBCLANG_PATH"); f=hit(lp) + ([lp] if lp and os.path.isfile(lp) else []) if lp else []; pre=(lambda r: (r.stdout.splitlines() or [""])[0] if r.returncode==0 else "")(subprocess.run(["llvm-config","--prefix"],capture_output=True,text=True)) if not lp and shutil.which("llvm-config") else ""; dirs=[os.path.join(pre,s) for s in ("bin","lib","lib64")] if pre else []; dirs+=[d for v in ("LD_LIBRARY_PATH","LIBRARY_PATH") for d in os.environ.get(v,"").split(":") if d]; dirs+=[d for pat in ("/usr/local/llvm*/lib*","/usr/local/lib*/*/*","/usr/local/lib*/*","/usr/local/lib*","/usr/lib*/*/*","/usr/lib*/*","/usr/lib*") for d in sorted(glob.glob(pat))]; f=f or [p for d in dirs for p in hit(d)]; print(f[0] if f else ""); sys.exit(0 if f else 1)' 2>/dev/null
}

check_libclang() {
  local found
  if found=$(probe_libclang); then
    line ok libclang "$found"
  else
    line missing libclang "no libclang.so / libclang-*.so found (bindgen needs it for the csbgen-bindings --check row; distro clang/libclang, or LIBCLANG_PATH)"
  fi
}

check_yaml() {
  if python3 -c 'import yaml' 2>/dev/null; then
    line ok python3-yaml
  else
    line missing python3-yaml "python3 -c 'import yaml' failed (distro package python3-yaml / PyYAML)"
  fi
}

check_glslang() {
  local cmd=${GLSLANG:-glslangValidator} out
  out=$("$cmd" --version 2>/dev/null) || {
    line missing glslangValidator "$cmd not on PATH (distro package glslang; GLSLANG names it)"
    return
  }
  line ok glslangValidator "${out%%$'\n'*}"
}

# lz4: the second-stage LZ4 vectors of tools/check.sh (am62p-mkboot.py
# stage2-vectors, --compress lz4). It is in the ZEPHYR_WS entry's packages
# (tools/cts/deps.toml), so --install brings it with that entry's set.
check_lz4() {
  local out
  out=$("${LZ4:-lz4}" --version 2>&1) || {
    line missing lz4 "${LZ4:-lz4} not runnable (\$LZ4, else lz4 on PATH: Debian lz4, Gentoo app-arch/lz4): the second-stage LZ4 vectors"
    return
  }
  line ok lz4 "${out%%$'\n'*}"
}

# dtc: tools/check.sh's rpi_5 fdt_walk host test builds its tree with it (a
# gap without it) and the board and Zephyr image rows compile device trees.
check_dtc() {
  local out
  out=$(dtc --version 2>&1) || {
    line missing dtc "dtc not on PATH (Debian device-tree-compiler, Gentoo sys-apps/dtc): the fdt_walk host test and the device-tree rows"
    return
  }
  line ok dtc "${out%%$'\n'*}"
}

# mtools and dosfstools: tools/rpi5/boot-partition-selftest.sh (the row "tools
# rpi5 boot-partition.sh ..." of its header) builds a FAT32 image
# with mkfs.vfat (dosfstools) and mcopy and mdir (mtools); without them it
# exits 77 "GAP: mtools missing". --install installs both packages.
check_fat_tools() {
  local c p
  for c in mkfs.vfat:dosfstools mcopy:mtools mdir:mtools; do
    p=${c#*:}
    c=${c%%:*}
    if command -v "$c" >/dev/null 2>&1; then
      line ok "$c" "$(command -v "$c")"
    else
      line missing "$c" "not on PATH (distro package $p; --install installs it): the rpi5 boot-partition.sh row would gap (exit 77)"
    fi
  done
}

# aarch64 C compiler: tools/v3d/check71.d/xbuild71.sh cross-compiles the v3d71
# host checks with one (a gap without it). The candidates and their order are
# those of that script: aarch64-zephyr-elf-gcc under ZEPHYR_SDK_INSTALL_DIR,
# clang --target=aarch64-none-elf (alone, then with --sysroot when
# /usr/aarch64-linux-gnu exists), aarch64-linux-gnu-gcc; the first that
# compiles a probe is reported. Keep the two in step.
check_xcc() {
  local candidates=() gcc c d tmp found=
  if [ -n "${ZEPHYR_SDK_INSTALL_DIR:-}" ]; then
    for gcc in "$ZEPHYR_SDK_INSTALL_DIR/gnu/aarch64-zephyr-elf/bin/aarch64-zephyr-elf-gcc" \
               "$ZEPHYR_SDK_INSTALL_DIR/aarch64-zephyr-elf/bin/aarch64-zephyr-elf-gcc"; do
      [ -x "$gcc" ] && candidates+=("$gcc")
    done
  fi
  if command -v clang >/dev/null 2>&1; then
    candidates+=("clang --target=aarch64-none-elf")
    [ -d /usr/aarch64-linux-gnu ] && candidates+=("clang --target=aarch64-none-elf --sysroot=/usr/aarch64-linux-gnu")
  fi
  if command -v aarch64-linux-gnu-gcc >/dev/null 2>&1; then
    candidates+=("aarch64-linux-gnu-gcc")
  fi
  tmp=$(mktemp -d)
  printf '#include <stddef.h>\n#include <stdint.h>\n#include <stdio.h>\n#include <stdlib.h>\n#include <string.h>\n#include <unistd.h>\nint probe(void) { return 0; }\n' >"$tmp/probe.c"
  for c in "${candidates[@]}"; do
    read -r -a d <<<"$c"
    if "${d[@]}" -c "$tmp/probe.c" -o "$tmp/probe.o" >/dev/null 2>&1; then
      found=$c
      break
    fi
  done
  rm -rf "$tmp"
  if [ -n "$found" ]; then
    line ok aarch64-cc "$found"
  else
    line missing aarch64-cc "no aarch64 C compiler that builds a probe (the xbuild71 row would be a gap): the Zephyr SDK (ZEPHYR_SDK_INSTALL_DIR, aarch64-zephyr-elf-gcc), Debian gcc-aarch64-linux-gnu, Gentoo cross-aarch64-linux-gnu, or clang with a target C library"
  fi
}

# The aarch64 GNU gcc the Pi 5 rows (xbuild71, E1) can use without a Zephyr
# SDK. Reported on its own so the missing package is named; check_xcc above
# decides whether any compiler builds a probe.
check_aarch64_gcc() {
  local out sdk=${ZEPHYR_SDK_INSTALL_DIR:-} g
  if ! aarch64-linux-gnu-gcc --version >/dev/null 2>&1 && [ -n "$sdk" ]; then
    # The Zephyr SDK's aarch64-zephyr-elf-gcc is xbuild71's first candidate
    # (check_xcc), so the GNU gcc is not missing input then.
    for g in "$sdk/gnu/aarch64-zephyr-elf/bin/aarch64-zephyr-elf-gcc" \
             "$sdk/aarch64-zephyr-elf/bin/aarch64-zephyr-elf-gcc"; do
      if [ -x "$g" ]; then
        line ok aarch64-linux-gnu-gcc "not on PATH, not needed: the Zephyr SDK supplies the aarch64 compiler ($g)"
        return
      fi
    done
  fi
  out=$(aarch64-linux-gnu-gcc --version 2>&1) || {
    line warn aarch64-linux-gnu-gcc "missing: not on PATH (Debian gcc-aarch64-linux-gnu, Gentoo cross-aarch64-linux-gnu via crossdev, Fedora gcc-aarch64-linux-gnu): the xbuild71 row uses it when no Zephyr SDK or clang target compiler is there"
    return
  }
  line ok aarch64-linux-gnu-gcc "${out%%$'\n'*}"
}

# ZEPHYR_SDK_INSTALL_DIR: the Zephyr SDK of the Zephyr image rows and of
# xbuild71's first candidate (aarch64-zephyr-elf-gcc). Never installed here.
check_zephyr_sdk() {
  local d=${ZEPHYR_SDK_INSTALL_DIR:-} gcc
  if [ -z "$d" ]; then
    line warn ZEPHYR_SDK_INSTALL_DIR "missing: not set (the Zephyr image rows would gap): tools/cts/deps-env.sh --build ZEPHYR_SDK_INSTALL_DIR, or export it as the Zephyr SDK 1.0.1 directory (docs/es3/zephyr-env.md)"
    return
  fi
  for gcc in "$d/gnu/aarch64-zephyr-elf/bin/aarch64-zephyr-elf-gcc" \
             "$d/aarch64-zephyr-elf/bin/aarch64-zephyr-elf-gcc"; do
    if [ -x "$gcc" ]; then
      line ok ZEPHYR_SDK_INSTALL_DIR "$d"
      return
    fi
  done
  line warn ZEPHYR_SDK_INSTALL_DIR "missing: $d has no aarch64-zephyr-elf-gcc (SDK installed without the aarch64 toolchain): setup.sh -t aarch64-zephyr-elf, or tools/cts/deps-env.sh --build ZEPHYR_SDK_INSTALL_DIR"
}

# V3D_SHC: Mesa's v3d_shc, the V3D 7.1 shader tool tools/v3d/check71.d/
# gltest_mesa71.sh runs (without it the row still passes: it skips the
# regeneration, line 171 of the script; only a V3D_SHC naming a non-executable
# is a gap, line 63). Resolved as that script does:
# V3D_SHC, else MESA_V3D_TREE/build-v3d/src/broadcom/v3d_shc.
check_v3d_shc() {
  local shc=${V3D_SHC:-} tree=${MESA_V3D_TREE:-}
  if [ -z "$shc" ] && [ -n "$tree" ]; then
    shc=$tree/build-v3d/src/broadcom/v3d_shc
  fi
  if [ -n "$shc" ] && [ -x "$shc" ]; then
    line ok V3D_SHC "$shc"
  else
    line warn V3D_SHC "missing: no executable v3d_shc (V3D_SHC or MESA_V3D_TREE): build it in a Mesa 26.2.1 tree and export V3D_SHC (tools/v3d/README.md, Set up once: ninja -C build-v3d src/broadcom/v3d_shc); without it the gltest_mesa71 row is not a gap: it checks the committed files against Mesa's packer and disassembler and does not run the regeneration and the control (a V3D_SHC set to something that is not an executable v3d_shc is a gap)"
  fi
}

# MESA_V3D_TREE's libraries: the v3d rows of tools/check.sh (job_check) and
# tools/v3d/check71.d (job71, tex71, triangle71, tiling71, gltest_mesa71)
# link these from build-v3d when MESA_V3D_TREE names a built tree.
# libbroadcom_cle.a is not a dependency of the v3d_shc target, so a tree built
# with only `ninja -C build-v3d src/broadcom/v3d_shc` lacks it and those rows
# fail to link (the full gate on 4cf4a19a). Reported like V3D_SHC: a `warn`
# line whose text says missing (never ok, never counted, so the CI job's
# --check step is unaffected), `missing` with GATE_FULL_RUN=1 like the disk
# lines. Unset MESA_V3D_TREE (the vendored reference build) and a tree
# without build-v3d (gate_exports unsets it, the rows gap) print nothing.
V3D_TREE_LIBS="src/broadcom/libbroadcom_v3d.a src/broadcom/cle/libbroadcom_cle.a src/broadcom/libv3d_neon.a src/util/libmesa_util.a"
check_v3d_tree_libs() {
  local tree=${MESA_V3D_TREE:-} l lack="" bad=warn
  [ -n "$tree" ] && [ -d "$tree/build-v3d" ] || return 0
  tree=${tree%/}
  for l in $V3D_TREE_LIBS; do
    [ -f "$tree/build-v3d/$l" ] || lack="$lack $l"
  done
  if [ -z "$lack" ]; then
    line ok MESA_V3D_TREE_libs "$tree/build-v3d"
    return
  fi
  [ "${GATE_FULL_RUN-}" = 1 ] && bad=missing
  line "$bad" MESA_V3D_TREE_libs "missing:$lack in $tree/build-v3d: build them with ninja -C $tree/build-v3d$lack (tools/v3d/README.md, Set up once); the v3d job_check and check71 rows would fail to link"
}

# MESA_ETNA_TREE: the Mesa 26.2.1 etnaviv tree of the ST Vivante gate rows
# (tools/vivante/gate_st.sh, gen_shader_table.py --st; issues #7, #1281). It
# is validated by tools/vivante/mesa-etna-build.sh --check, which takes the
# directory that holds mesa-26.2.1 (the tree's parent) and prints the tree it
# found; that must be the tree named. Never a pass when unset or incomplete:
# a `warn` gap line with the hint, like V3D_SHC (the rows are a named gap).
check_mesa_etna_tree() {
  local tree=${MESA_ETNA_TREE-} out hint
  hint="build it with tools/vivante/mesa-etna-build.sh (tools/vivante/README.md, \"Building it\"), then export MESA_ETNA_TREE=<dir>/mesa-26.2.1 (tools/cts/deps-env.sh --present does); the ST hwdb, golden-stream and shader-table rows would gap"
  if [ -z "$tree" ]; then
    line warn MESA_ETNA_TREE "missing: unset: $hint"
    return
  fi
  tree=${tree%/}
  if out=$("$(dirname "$0")/vivante/mesa-etna-build.sh" --check "$(dirname "$tree")" 2>&1) &&
     [ "$out" = "MESA_ETNA_TREE=$tree" ]; then
    line ok MESA_ETNA_TREE "$tree"
  else
    line warn MESA_ETNA_TREE "missing: $tree is not a complete tree (${out:-no output}): $hint"
  fi
}

check_pkgconfig() {
  local m out
  if ! command -v pkg-config >/dev/null 2>&1; then
    line missing pkg-config-expat "pkg-config is not installed"
    line missing pkg-config-zlib "pkg-config is not installed"
    return
  fi
  for m in expat zlib; do
    if pkg-config --exists "$m" 2>/dev/null; then
      out=$(pkg-config --modversion "$m" 2>/dev/null)
      line ok "pkg-config-$m" "$out"
    else
      line missing "pkg-config-$m" "pkg-config --exists $m failed (distro dev package for $m)"
    fi
  done
}

# The Mali-G610's CSF firmware, which is never committed: check.sh's
# "yakogl-drivers gpu::mali on the board's mali_csffw.bin" row reads
# $MALI_CSFFW, else deps-env.sh's place for it, and is a gap when the file is
# missing. Resolved the same way as check.sh (mali_csffw=...).
mali_csffw_path() {
  local f=${MALI_CSFFW-}
  if [ -z "$f" ]; then
    f=$("$(dirname "$0")/cts/deps-env.sh" --layout 2>/dev/null)/mali-csffw/mali_csffw.bin
  fi
  printf '%s' "$f"
}

check_mali_csffw() {
  local f
  f=$(mali_csffw_path)
  if [ -f "$f" ]; then
    line ok MALI_CSFFW "$f"
  else
    line missing MALI_CSFFW "$f not found (the gpu::mali row would gap): tools/cts/deps-env.sh --build MALI_CSFFW, or set MALI_CSFFW to the board's mali_csffw.bin"
  fi
}

# The dEQP stage 1 the "imx8m_nano_evk deqp image" row (driver/boards/
# check.rows) links: $DEQP_STAGE1, else deps-env.sh's place for it, as
# check.sh's ROW_PATHS has it. The row is a gap without its gles2 package.
# A `warn` line, like MESA_ETNA_TREE: the gate job runs --check before the
# rows, and a `missing` would stop every job on a runner without it.
check_deqp_stage1() {
  local d=${DEQP_STAGE1-}
  [ -n "$d" ] || d=$("$(dirname "$0")/cts/deps-env.sh" --layout 2>/dev/null)/deqp-stage1-imx8mp
  if [ -f "$d/build/modules/gles2/libdeqp-gles2-package.a" ]; then
    line ok DEQP_STAGE1 "$d"
  else
    line warn DEQP_STAGE1 "missing: $d has no build/modules/gles2/libdeqp-gles2-package.a (the imx8m_nano_evk deqp image row would gap): tools/cts/deps-env.sh --build --board imx8mp DEQP_STAGE1, or set DEQP_STAGE1 to a gles2 stage 1 of tools/cts/imx8mp-deqp-stage1.sh"
  fi
}

# The glmark2 sources the "glmark2 corpus generated from GLMARK2_SRC" row
# reads (check.sh). Accepted exactly as tools/hostharness/glmark2/run.sh
# accepts the tree it is handed: it holds src/default-benchmarks.h, and it is
# either a git checkout of its own at the pinned commit without local changes
# (an archive carries no git metadata, so it cannot pass that test), or the
# GitHub archive of that commit, whose directory name is its provenance. The
# commit belongs to run.sh; nothing here names a host path.

# The pinned commit, read from run.sh's own COMMIT= line so this check and
# the row cannot drift apart. Empty when run.sh has none.
glmark2_pin() {
  sed -n 's/^COMMIT=\([0-9a-f]\{40\}\)\([^0-9a-f].*\)\?$/\1/p' \
    "$(dirname "$0")/hostharness/glmark2/run.sh" 2>/dev/null | head -n 1
}

# Print how $GLMARK2_SRC is such a tree, and exit 0, exactly when run.sh
# would accept it; exit 1 silently otherwise.
glmark2_provenance() {
  local commit src head dirty
  commit=$(glmark2_pin)
  [ -n "$commit" ] || return 1
  [ -n "${GLMARK2_SRC-}" ] || return 1
  # the physical path: run.sh compares it with git's resolved top level, so
  # a symlink to the tree (the dependency layout's glmark2-src) passes too.
  src=$(cd "$GLMARK2_SRC" 2>/dev/null && pwd -P) || return 1
  [ -f "$src/src/default-benchmarks.h" ] || return 1
  if [ "$(git -C "$src" rev-parse --show-toplevel 2>/dev/null)" = "$src" ]; then
    head=$(git -C "$src" rev-parse HEAD 2>/dev/null)
    dirty=$(git -C "$src" status --porcelain --untracked-files=no 2>/dev/null)
    [ "$head" = "$commit" ] && [ -z "$dirty" ] || return 1
    printf 'git checkout at %s' "$commit"
  elif [ "$(basename "$src")" = "glmark2-$commit" ]; then
    printf "GitHub archive glmark2-%s (not a git tree: the commit is the archive's name)" "$commit"
  else
    return 1
  fi
}

check_glmark2_src() {
  local commit provenance hint src
  if provenance=$(glmark2_provenance); then
    line ok GLMARK2_SRC "$provenance ($GLMARK2_SRC)"
    return
  fi
  commit=$(glmark2_pin)
  if [ -z "$commit" ]; then
    line missing GLMARK2_SRC "the pinned commit is not readable from tools/hostharness/glmark2/run.sh (its COMMIT= line)"
    return
  fi
  hint="git clone https://github.com/glmark2/glmark2 <dir> && git -C <dir> checkout --detach $commit, or unpack the GitHub archive of $commit so that the directory is named glmark2-$commit, then set GLMARK2_SRC=<dir>; tools/cts/deps-env.sh --build GLMARK2_SRC does the first into its layout"
  if [ -n "${GLMARK2_SRC-}" ] && src=$(cd "$GLMARK2_SRC" 2>/dev/null && pwd -P) &&
    [ -f "$src/src/default-benchmarks.h" ] &&
    [ "$(git -C "$src" rev-parse --show-toplevel 2>/dev/null)" = "$src" ]; then
    line missing GLMARK2_SRC "$src is a git checkout other than the pinned $commit without local changes (the glmark2 corpus row would gap): git -C \"$src\" checkout --detach $commit"
  else
    line missing GLMARK2_SRC "GLMARK2_SRC='${GLMARK2_SRC-}' names no glmark2 tree at the pinned $commit: neither a git checkout of it without local changes nor the archive directory glmark2-$commit: $hint"
  fi
}

# The dEQP shader tree the shaderc corpus part of tests/es3_shaderc_corpus.rs
# reads (the full-suite rows of the host-test,gpu-powervr,shaderc-online and
# host-test,gpu-vivante,shaderc-online configurations run it). Unset, the test
# prints that it skipped and passes; set, it expect()s the directory to be
# readable and measures every .test file in it, so a value naming a missing
# path fails those rows. The repository pins no VK-GL-CTS revision (it only
# names the checkout's default place, ~/com/github/KhronosGroup/VK-GL-CTS in
# tools/cts/cts-build.sh), so none is named here either.
check_deqp_gles3_dir() {
  local d=${DEQP_GLES3_TEST_DIR-} n
  if [ -z "$d" ]; then
    line ok DEQP_GLES3_TEST_DIR "unset: the es3_shaderc_corpus corpus part is skipped and passes; set it to a VK-GL-CTS data/gles3/shaders directory to run it"
    return
  fi
  if [ ! -d "$d" ]; then
    line missing DEQP_GLES3_TEST_DIR "$d is not a directory (the shaderc-online suite rows would fail in es3_shaderc_corpus): unset it, or point it at data/gles3/shaders of a VK-GL-CTS checkout (this repository pins no revision; tools/cts/cts-build.sh uses ~/com/github/KhronosGroup/VK-GL-CTS by default)"
    return
  fi
  n=$(find "$d" -maxdepth 1 -type f -name '*.test' 2>/dev/null | wc -l)
  if [ "$n" -gt 0 ]; then
    line ok DEQP_GLES3_TEST_DIR "$d ($n .test files)"
  else
    line missing DEQP_GLES3_TEST_DIR "$d holds no .test file (not a data/gles3/shaders directory of a VK-GL-CTS checkout): unset it or point it at that directory"
  fi
}

# The PowerVR firmware header the AM62P image rows embed (check.sh,
# needs_pvr_fw_blob). It is gitignored and never committed; this only reports.
check_pvr_fw_blob() {
  local f
  f=$(dirname "$0")/../driver/src/fw/pvr_fw_blob.h
  if [ ! -d "$(dirname "$f")" ]; then
    line missing driver/src/fw "$(dirname "$f") is not a directory (pvr_fw_blob.h goes there; the AM62P image rows would gap): mkdir it and copy the blob in from PVR_FW_BLOB (never committed)"
  elif [ -f "$f" ]; then
    line ok pvr_fw_blob.h "$f"
  else
    line missing pvr_fw_blob.h "$f not found (the AM62P image rows would gap): copy it in by hand, e.g. from the path in PVR_FW_BLOB (never fetched, never committed)"
  fi
}

# The capture_spm_load of the Mesa build PCO_SHC came from, which check.sh's
# "gen tools/pco_shc/spm_load == gen_spm_load.py capture" row regenerates the
# partial render's load shader with and compares byte for byte; without a
# program the row is a gap naming the build. Printed the way
# tools/gate/rows/pvr-spm-load.sh resolves one (--capture): the PCO_SPM_LOAD_CAPTURE variable, then beside the
# resolved PCO_SHC (the tools/README.md form: PCO_SHC in the build directory,
# or a link into it), then the deps layout's Mesa tree at <PCO_SHC's
# directory>.src. A host prepared before tools/cts/deps.toml's entry has
# pco_shc and not this program. Without PCO_SHC the row is a gap naming
# PCO_SHC itself, so nothing is reported in that case; check_env_tree below
# reports the variable itself (unset is ok).
pco_spm_load_capture_path() {
  local p
  for p in "${PCO_SPM_LOAD_CAPTURE-}" \
           "$(dirname "$(readlink -f "${PCO_SHC-}")")/capture_spm_load" \
           "$(dirname "${PCO_SHC-}").src/mesa-26.2.1/build/src/imagination/vulkan/capture_spm_load"; do
    if [ -n "$p" ] && [ -x "$p" ]; then printf '%s' "$p"; return 0; fi
  done
  return 1
}

check_pco_spm_load_capture() {
  local p
  if [ -z "${PCO_SHC-}" ] || [ ! -x "${PCO_SHC-}" ]; then
    return 0
  fi
  if p=$(pco_spm_load_capture_path); then
    line ok PCO_SPM_LOAD_CAPTURE "$p"
  else
    line missing PCO_SPM_LOAD_CAPTURE "no capture_spm_load at PCO_SPM_LOAD_CAPTURE='${PCO_SPM_LOAD_CAPTURE-}' or beside PCO_SHC='${PCO_SHC-}' (the spm_load gen row would gap): tools/cts/deps-env.sh --build PCO_SPM_LOAD_CAPTURE"
  fi
}

# HAL_NXP_DIR, ZEPHYR_WS and PCO_SHC override the deps layout when set, so a
# value that names no built tree turns rows into gaps or failures (e.g.
# "imx8mp regs.rs: no hal_nxp at <HAL_NXP_DIR>"). Unset is ok: deps-env.sh
# --present supplies the layout. Set, each is tested against the marker
# tools/cts/deps.toml gives for its entry.
check_env_tree() {
  local var=$1 marker=$2 kind=$3 v
  v=${!var-}
  if [ -z "$v" ]; then
    line ok "$var" "unset: tools/cts/deps-env.sh --present supplies the layout"
    return
  fi
  if [ "$kind" = exe ]; then
    if [ -f "$v" ] && [ -x "$v" ]; then
      line ok "$var" "$v"
    else
      line missing "$var" "$v is not an executable program (rows that run it would gap): unset $var, or point it at the built $marker (tools/cts/deps-env.sh --build $var)"
    fi
  elif [ -f "$v/$marker" ]; then
    line ok "$var" "$v"
  else
    line missing "$var" "$v has no $marker (not a built tree; rows that need it would fail or gap): unset $var, or point it at a built tree (tools/cts/deps-env.sh --build $var)"
  fi
}

# A CC_aarch64_unknown_none that names no executable breaks the aarch64 rows
# (build.rs uses it instead of clang on PATH). Silent when it is unset.
check_cc_aarch64() {
  local cc=${CC_aarch64_unknown_none-}
  [ -n "$cc" ] || return 0
  if command -v "$cc" >/dev/null 2>&1; then
    line ok CC_aarch64_unknown_none "$cc"
  else
    line missing CC_aarch64_unknown_none "$cc is not an executable: unset it (build.rs then falls back to clang on PATH) or point it at a working compiler, e.g. /usr/bin/clang"
  fi
}

# The one disk need of a full gate run, in GB, under the disk redesign
# (gate-disk-redesign, PR #26899: YAKOGL_CHECK_PRUNE=1 frees target space
# between build-configuration groups, CARGO_INCREMENTAL=0). Basis, from the
# plan 344 items gate-disk-figures was built on (commit 03b1d7ae2 and later):
#   largest group peak  Mali+PVR 18.8 GiB (disk-peak-mali-pvr-2; V3D+Vivante
#                       is smaller, about 12.2 GiB, disk-peak-v3d-gc-2 at
#                       c88a8892); both are measured peaks, neither ran out
#                       of disk, so neither is only a lower bound
#   persists            Zephyr/driver/precompile/aarch64 rows, at most about
#                       10 GB unpruned (gate-walk-zephyr-driver), and the
#                       host/GL-core/shaderc builds, about 0.5 GB
#                       (gate-walk-tests-rest)
#   sum                 about 29.3 GB; plus a margin of about 10 GB
#                       (the groups are measured separately, and the
#                       redesign's prune threshold is 16 GiB free) = 40 GB.
# Not measured: one whole run under the redesign (gate-final-9 measures it;
# correct this figure from its peak). A run without YAKOGL_CHECK_PRUNE=1 keeps
# every group and needs more (an earlier walk measured about 220 GB).
GATE_DEFAULT_MIN_FREE_GB=40

# The disk a full gate run needs and CARGO_INCREMENTAL (docs/ci.md 3.7).
check_gate_disk() {
  local dir bad=warn def=$GATE_DEFAULT_MIN_FREE_GB min free_kb free_gb probe
  min=${YAKOGL_GATE_MIN_FREE_GB:-${GATE_MIN_FREE_GB:-$def}}
  [ -n "${YAKOGL_GATE_MIN_FREE_GB-}" ] && bad=missing
  [ "${GATE_FULL_RUN-}" = 1 ] && bad=missing
  case $min in ''|*[!0-9]*) min=$def ;; esac
  dir=$(cargo metadata --format-version 1 --no-deps 2>/dev/null |
    sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')
  [ -n "$dir" ] || dir=${CARGO_TARGET_DIR:-target}
  line ok gate-target-dir "$dir"
  case $dir in
    /tmp|/tmp/*|/var/tmp|/var/tmp/*)
      line "$bad" gate-target-tmp "$dir is under /tmp (memory on some hosts): set CARGO_TARGET_DIR to a larger disk" ;;
  esac
  probe=$dir
  while [ ! -d "$probe" ] && [ "$probe" != / ] && [ "$probe" != . ]; do
    probe=$(dirname "$probe")
  done
  free_kb=$(df -Pk "$probe" 2>/dev/null | awk 'NR==2 {print $4}')
  case $free_kb in
    ''|*[!0-9]*) line warn gate-disk "cannot read the free space of $probe" ;;
    *)
      free_gb=$((free_kb / 1048576))
      if [ "$free_gb" -ge "$min" ]; then
        line ok gate-disk "$free_gb GB free, a full run needs $min GB"
      else
        line "$bad" gate-disk "$free_gb GB free, a full run needs $min GB (YAKOGL_GATE_MIN_FREE_GB): use CARGO_INCREMENTAL=0, a CARGO_TARGET_DIR on a larger disk (never /tmp), or cargo clean of the old target"
      fi ;;
  esac
  if [ "${CARGO_INCREMENTAL-}" = 0 ]; then
    line ok gate-cargo-incremental "CARGO_INCREMENTAL=0"
  else
    line "$bad" gate-cargo-incremental "CARGO_INCREMENTAL=${CARGO_INCREMENTAL-unset}: export CARGO_INCREMENTAL=0 for a full run (debug/incremental was 80 GB on 760aad3d)"
  fi
}

# Free disk for a full gate (docs/ci.md 3.8): the filesystem of CARGO_TARGET_DIR
# (default ~/.cache/yakogl/ci-target) and of the repository's build/ directory
# each need the one figure of check_gate_disk (GATE_DEFAULT_MIN_FREE_GB,
# overridden by YAKOGL_GATE_MIN_FREE_GB). A shortfall is `warn` unless
# YAKOGL_GATE_MIN_FREE_GB is set or GATE_FULL_RUN=1, then `missing`.
check_disk() {
  local def=$GATE_DEFAULT_MIN_FREE_GB min bad=warn d probe kb gb name root
  min=${YAKOGL_GATE_MIN_FREE_GB:-$def}
  [ -n "${YAKOGL_GATE_MIN_FREE_GB-}" ] && bad=missing
  [ "${GATE_FULL_RUN-}" = 1 ] && bad=missing
  case $min in ''|*[!0-9]*) min=$def ;; esac
  root=$(cd "$(dirname "$0")/.." && pwd)
  for d in "${CARGO_TARGET_DIR:-$HOME/.cache/yakogl/ci-target}" "$root/build"; do
    probe=$d
    while [ ! -d "$probe" ] && [ "$probe" != / ] && [ "$probe" != . ]; do
      probe=$(dirname "$probe")
    done
    name=disk
    case $d in */build) name=disk-build ;; esac
    kb=$(df -Pk "$probe" 2>/dev/null | awk 'NR==2 {print $4}')
    case $kb in
      ''|*[!0-9]*) line warn "$name" "cannot read the free space of $probe" ;;
      *)
        gb=$((kb / 1048576))
        if [ "$gb" -ge "$min" ]; then
          line ok "$name" "$gb GB free, need $min GB ($d)"
        else
          line "$bad" "$name" "$gb GB free on the filesystem of $d, a full gate needs about $min GB (YAKOGL_GATE_MIN_FREE_GB)"
        fi ;;
    esac
  done
}

# A CI runner (an actions-runner directory with a _work tree, found from
# $HOME or $RUNNER_WORKSPACE) on the filesystem of the cargo target directory:
# its builds fill the disk during a full run (gate-final-5, gate-final-6).
# `warn` unless GATE_FULL_RUN=1 or YAKOGL_GATE_MIN_FREE_GB is set, as check_disk.
check_runner_fs() {
  local bad=warn dir probe tdev w rdev found="" d works=()
  [ "${GATE_FULL_RUN-}" = 1 ] && bad=missing
  [ -n "${YAKOGL_GATE_MIN_FREE_GB-}" ] && bad=missing
  dir=${CARGO_TARGET_DIR:-$HOME/.cache/yakogl/ci-target}
  probe=$dir
  while [ ! -d "$probe" ] && [ "$probe" != / ] && [ "$probe" != . ]; do
    probe=$(dirname "$probe")
  done
  tdev=$(stat -c %d "$probe" 2>/dev/null)
  if [ -z "$tdev" ]; then
    line warn runner-fs "cannot read the filesystem of $probe"
    return
  fi
  for d in "$HOME"/actions-runner*/_work; do
    [ -d "$d" ] && works+=("$d")
  done
  if [ -n "${RUNNER_WORKSPACE-}" ]; then
    w=$RUNNER_WORKSPACE
    while [ "$w" != / ] && [ "$w" != . ] && [ "$(basename "$w")" != _work ]; do w=$(dirname "$w"); done
    [ "$(basename "$w")" = _work ] && [ -d "$w" ] && works+=("$w")
  fi
  for w in "${works[@]}"; do
    rdev=$(stat -c %d "$w" 2>/dev/null)
    [ "$rdev" = "$tdev" ] && found="$found $w"
  done
  if [ -n "$found" ]; then
    line "$bad" runner-fs "a CI runner work tree is on the filesystem of $dir:$found; its builds fill the disk during a full run: put CARGO_TARGET_DIR on another filesystem, or run the gate on a host without a runner"
  elif [ "${#works[@]}" -gt 0 ]; then
    line ok runner-fs "a CI runner work tree exists but not on the filesystem of $dir"
  else
    line ok runner-fs "no CI runner work tree (actions-runner*/_work under HOME, RUNNER_WORKSPACE) found"
  fi
}

# The locale the environment names must be installed. LC_ALL wins over
# LC_CTYPE over LANG; the first of the three that is set (an empty value
# names nothing, as on every other consumer of these variables) is the
# name compared with `locale -a`, case-insensitively and with utf8 and
# UTF-8 the same. C, POSIX and C.* are built into every C library and
# need no installation. Without a locale command the name cannot be
# told, so nothing is reported.
check_locale() {
  local v var="" val="" want have
  for v in LC_ALL LC_CTYPE LANG; do
    if [ -n "${!v-}" ]; then
      var=$v val=${!v}
      break
    fi
  done
  case $val in
    "" | C | POSIX | C.*) return ;;
  esac
  command -v locale >/dev/null 2>&1 || return
  want=$(printf '%s' "$val" | tr '[:upper:]' '[:lower:]' | sed 's/utf-8/utf8/')
  have=$(locale -a 2>/dev/null | tr '[:upper:]' '[:lower:]' | sed 's/utf-8/utf8/')
  if grep -qxF -- "$want" <<<"$have"; then
    line ok locale "$var=$val"
  else
    line missing locale "$var=$val is not an installed locale (locale -a does not list it; the tools rows of tools/check.sh would fail on it): export LC_ALL=C, or install the locale"
  fi
}

run_checks() {
  check_locale
  check_disk
  check_gate_disk
  check_runner_fs
  check_cargo
  check_rustup_target aarch64-unknown-none
  # the board target of yakogl-mali-panthor (check.sh's mali gltest rows)
  check_rustup_target aarch64-unknown-linux-gnu
  check_softfloat_target
  check_clippy
  check_rustfmt
  check_cc
  check_clang
  check_libclang
  check_yaml
  check_glslang
  check_lz4
  check_dtc
  check_fat_tools
  check_xcc
  check_aarch64_gcc
  check_zephyr_sdk
  check_v3d_shc
  check_v3d_tree_libs
  check_mesa_etna_tree
  check_pkgconfig
  check_mali_csffw
  check_deqp_stage1
  check_glmark2_src
  check_deqp_gles3_dir
  check_pvr_fw_blob
  check_pco_spm_load_capture
  check_cc_aarch64
  check_env_tree HAL_NXP_DIR zephyr/module.yml file
  check_env_tree ZEPHYR_WS .west/config file
  check_env_tree PCO_SHC pco_shc exe
  check_env_tree DEQP_GLES2_TEST_DIR conditionals.test file
  check_env_tree DEQP_ES2_PROGRAMS index.tsv file
}

# ---------------------------------------------------------------------------
# install
# ---------------------------------------------------------------------------

run() {
  printf '+ %s\n' "$*"
  "$@"
}

# apt: the packages tools/check.sh needs, plus (below) the packages of every
# entry of tools/cts/deps.toml, so an entry's packages reach this script
# without a second edit.
apt_packages=(clang libclang-dev python3-yaml glslang-tools pkg-config libexpat1-dev zlib1g-dev mtools dosfstools)
# Gentoo-like: the same tools as portage categories.
emerge_packages=(sys-devel/clang sys-libs/clang dev-python/pyyaml virtual/pkgconfig dev-libs/expat sys-libs/zlib media-libs/glslang sys-fs/mtools sys-fs/dosfstools)

# add_dep_packages <array name> <family>: append deps.toml's packages of the
# family to the array, each once.
add_dep_packages() {
  local -n arr=$1
  local p q have
  while IFS= read -r p; do
    have=0
    for q in "${arr[@]}"; do [ "$q" = "$p" ] && have=1; done
    [ "$have" -eq 1 ] || arr+=("$p")
  done < <("$(dirname "$0")/cts/deps-env.sh" --packages "$2" 2>/dev/null)
}
add_dep_packages apt_packages apt
add_dep_packages emerge_packages portage

install_rustup() {
  if ! command -v rustup >/dev/null 2>&1; then
    echo "rustup is not installed: install it first (https://rustup.rs); the cargo rows cannot be prepared without it."
    return
  fi
  run rustup component add clippy rustfmt
  local tc
  for tc in $(gate_toolchains); do
    run rustup target add --toolchain "$tc" aarch64-unknown-none \
      aarch64-unknown-none-softfloat aarch64-unknown-linux-gnu
  done
}

# apt_missing: the apt packages of the list that dpkg does not have installed.
apt_missing() {
  local p
  for p in "${apt_packages[@]}"; do
    [ "$(dpkg-query -W -f='${Status}' "$p" 2>/dev/null)" = "install ok installed" ] || echo "$p"
  done
}

# install_distro: returns 1 when packages stay missing (no passwordless sudo
# on apt, or no apt at all), 0 when every package is installed.
install_distro() {
  local missing
  if command -v apt-get >/dev/null 2>&1; then
    missing=$(apt_missing)
    if [ -z "$missing" ]; then
      echo "distro packages: all ${#apt_packages[@]} installed"
      return 0
    fi
    if sudo -n true 2>/dev/null; then
      # A runner that has just started runs its own unattended upgrade, which
      # holds the dpkg lock: apt-get waits for it (up to 10 minutes) instead
      # of failing at once (#11147; DPkg::Lock::Timeout, apt 1.9.11 and later).
      # shellcheck disable=SC2086 # the names are one per line, no spaces
      run sudo -n apt-get -o DPkg::Lock::Timeout=600 install -y $missing && return 0
      return 1
    fi
    echo "no passwordless sudo here; owner command:"
    echo "  sudo apt-get install -y $(printf '%s\n' $missing | paste -sd' ')"
    return 1
  fi
  if command -v emerge >/dev/null 2>&1 || [ -d /var/db/portage ]; then
    echo "Gentoo-like system detected; the emerge equivalents are:"
    echo "  emerge -1 --noreplace ${emerge_packages[*]}"
    if sudo -n true 2>/dev/null; then
      echo "with passwordless sudo: sudo -n emerge -1 --noreplace ${emerge_packages[*]}"
    fi
    return 1
  fi
  echo "no apt-get or emerge found: install clang, libclang, PyYAML, glslang,"
  echo "pkg-config, expat and zlib with this distribution's package manager."
  return 1
}

# A clang already on disk but not on PATH (a versioned or slotted install):
# Debian keeps clang under /usr/lib/llvm-<N>/bin, Gentoo under
# /usr/lib/llvm/<N>/bin. Prints the highest-versioned candidate.
find_clang() {
  local d c ver best="" bestver=""
  for d in /usr/lib/llvm-*/bin /usr/lib/llvm/*/bin /usr/bin /usr/local/bin "$HOME/.local/bin"; do
    [ -d "$d" ] || continue
    # clang and clang-<version> only: clangd, clang-format and clang-tidy
    # match clang* but are not compilers.
    for c in "$d"/clang "$d"/clang-[0-9]*; do
      [ -x "$c" ] || continue
      ver=$("$c" --version 2>/dev/null | sed -n '1s/.*version \([0-9.]*\).*/\1/p')
      [ -n "$ver" ] || continue
      if [ -z "$bestver" ] ||
        [ "$(printf '%s\n%s\n' "$bestver" "$ver" | sort -V | tail -n 1)" = "$ver" ]; then
        best=$c
        bestver=$ver
      fi
    done
  done
  [ -n "$best" ] || return 1
  printf '%s' "$best"
}

# A directory holding libclang.so* (Debian: /usr/lib/llvm-<N>/lib and
# /usr/lib/x86_64-linux-gnu; Gentoo: /usr/lib/llvm/<N>/lib).
find_libclang_dir() {
  local d f
  for d in /usr/lib/llvm-*/lib /usr/lib/llvm/*/lib \
    /usr/lib/x86_64-linux-gnu /usr/lib /usr/lib64 /usr/local/lib /usr/local/lib64; do
    [ -d "$d" ] || continue
    for f in "$d"/libclang.so "$d"/libclang-*.so "$d"/libclang.so.* "$d"/libclang-*.so.*; do
      [ -e "$f" ] || continue
      printf '%s' "$d"
      return 0
    done
  done
  return 1
}

# Print the values a machine would need exported or registered, without
# applying anything.
report_values() {
  local cc_path="" libdir
  if cc_path=$(env_cc); then
    :
  elif cc_path=$(command -v clang 2>/dev/null) && [ -n "$cc_path" ]; then
    :
  elif cc_path=$(find_clang); then
    echo "clang is installed but not on PATH: $cc_path"
    echo "to name it for build.rs (print only, not applied):"
    echo "  export CC_aarch64_unknown_none=$cc_path"
  fi
  if [ -n "$cc_path" ]; then
    echo "C compiler for the aarch64 rows (print only, not applied):"
    echo "  export CC_aarch64_unknown_none=$cc_path"
  fi
  if [ ! -f "$(mali_csffw_path)" ]; then
    echo "mali_csffw.bin is missing (print only, not run):"
    echo "  tools/cts/deps-env.sh --build MALI_CSFFW"
  fi
  if [ -z "$(glmark2_provenance)" ]; then
    echo "glmark2 at the pinned commit is missing (print only, not run):"
    echo "  tools/cts/deps-env.sh --build GLMARK2_SRC"
    echo "  git clone https://github.com/glmark2/glmark2 <dir> && git -C <dir> checkout --detach $(glmark2_pin), then set GLMARK2_SRC=<dir>"
  fi
  if [ -n "${PCO_SHC-}" ] && [ -x "${PCO_SHC-}" ] && ! pco_spm_load_capture_path >/dev/null; then
    echo "capture_spm_load (the Mesa build PCO_SHC came from) is missing (print only, not run):"
    echo "  tools/cts/deps-env.sh --build PCO_SPM_LOAD_CAPTURE"
  fi
  if ! probe_libclang >/dev/null 2>&1 && libdir=$(find_libclang_dir); then
    echo "libclang is on disk at $libdir (print only, not applied):"
    echo "  export LIBCLANG_PATH=$libdir"
  fi
}

# ---------------------------------------------------------------------------
# dependency entries and the gate's environment
# ---------------------------------------------------------------------------

deps_env() { "$(dirname "$0")/cts/deps-env.sh" "$@"; }

# Make what the layout lacks; deps-env.sh does the work and says per entry what
# it did. Its exit status only says some entry was not made.
install_deps() {
  echo "dependency entries (tools/cts/deps-env.sh --build-missing):"
  if ! deps_env --build-missing; then
    echo "some entries were not made (see the failed/nobuild lines above); the packages above are what the builds need"
  fi
}

# driver/src/fw/pvr_fw_blob.h: copied from the layout, never fetched or made.
install_pvr_fw_blob() {
  local dst src
  dst=$(dirname "$0")/../driver/src/fw/pvr_fw_blob.h
  [ -f "$dst" ] && return 0
  src=$(deps_env --layout 2>/dev/null)/pvr_fw_blob.h
  if [ -f "$src" ]; then
    mkdir -p "$(dirname "$dst")" && cp "$src" "$dst" &&
      echo "copied $src to $dst (gitignored, never commit it)"
  else
    echo "pvr_fw_blob.h cannot be fetched (the board's PowerVR firmware, driver/README.md): copy the host's existing one to $src and run $PROG --install again, or into $dst"
  fi
}

# The gate's environment as eval-able shell. check.sh reads only the
# environment, so deps-env.sh's values must be exported.
gate_exports() {
  local l t
  while IFS= read -r l; do
    printf 'export %s=%q\n' "${l%%=*}" "${l#*=}"
  done < <(deps_env 2>/dev/null)
  t=${CC_aarch64_unknown_none-}
  if [ -n "$t" ] && ! command -v "${t%% *}" >/dev/null 2>&1; then
    echo "unset CC_aarch64_unknown_none"
  fi
  t=${MESA_V3D_TREE-}
  if [ -n "$t" ] && [ ! -d "$t/build-v3d" ]; then
    echo "unset MESA_V3D_TREE"
  fi
}

# ---------------------------------------------------------------------------
# main
# ---------------------------------------------------------------------------

case ${1-} in
  --check)
    run_checks
    if [ "$missing_count" -gt 0 ]; then
      echo "missing: $missing_count item(s); run $PROG --install for tools (it fixes no disk or CARGO_INCREMENTAL line)"
      exit 1
    fi
    exit 0
    ;;
  --env)
    gate_exports
    exit 0
    ;;
  --install-packages)
    install_distro
    exit $?
    ;;
  --install)
    nodeps=0
    case ${2-} in
      "") ;;
      --no-deps) nodeps=1 ;;
      *) usage; exit 2 ;;
    esac
    install_rustup
    install_distro
    if [ "$nodeps" -eq 0 ]; then
      echo
      install_deps
    fi
    install_pvr_fw_blob
    echo
    envfile=$(deps_env --layout 2>/dev/null)/gate-env.sh
    if gate_exports > "$envfile.part" 2>/dev/null && [ -s "$envfile.part" ]; then
      mv "$envfile.part" "$envfile"
      echo "the gate's environment, also in $envfile (eval \"\$($PROG --env)\" or . $envfile):"
      sed 's/^/  /' "$envfile"
      eval "$(cat "$envfile")"
    else
      rm -f "$envfile.part"
      echo "no dependency layout to export from"
    fi
    echo
    echo "after install (with the exports above applied):"
    run_checks
    report_values
    if [ "$missing_count" -gt 0 ]; then
      echo "not complete: $missing_count tool(s) still missing; the owner commands above are what is left"
      exit 1
    fi
    exit 0
    ;;
  *)
    usage
    exit 2
    ;;
esac
