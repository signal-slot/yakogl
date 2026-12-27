#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# Build a dEQP module's libraries for pf_deqp (README.md, "pf_deqp"): the
# objects that tools/mali/panfrost links, beside YakoGL, into one program.
#
#   tools/mali/panfrost/deqp-build.sh [--module gles2|gles3] [--host] [--dry-run]
#
# --module is dEQP-GLES2 (the default) or dEQP-GLES3; MODULE below is its name.
#
# dEQP is VK-GL-CTS at the commit tools/cts/mali-deqp-build.sh builds for the
# NanoPC-T6 (its CTS_COMMIT), with the same platform port
# (tools/cts/cts-yakogl-target.patch) and, on top, the target
# deqp/cts-yakogl-static.patch adds: EGL and GLES2 linked directly, as the
# Zephyr boards' dEQP is, instead of dlopen()ed. Without --host the build is
# for aarch64 Linux with MALI_DEQP_TOOLCHAIN (tools/cts/deps.toml, the T6's
# cross gcc); --host builds for this machine with its cc and c++ (pf_deqp
# --mock on the host).
#
# What it writes, under BUILD:
#   BUILD/cts/          a --shared clone of the CTS with both patches
#   BUILD/build/        the CMake build (Ninja)
#   BUILD/lib/          what pf_deqp links (PF_DEQP_LIB=BUILD/lib), from deqp-MODULE's
#                       own link command (Ninja's), so nothing is listed twice:
#     libpf_deqp_main.a   its two objects, tcuMain.o (compiled with
#                         -Dmain=pf_deqp_main)
#                         and the package entry (linked whole: it registers the
#                         package from a static constructor)
#     libpf_deqp.a        every archive and other object it links, in one archive
#                         (one archive: the linker searches it until nothing new
#                         is needed, so the archives' order does not matter)
#     libs                its -l flags and the shared libraries it names by
#                         path (a host build may find the system's libpng
#                         and zlib), one a line
#     target              the Rust target triple the objects are for
#     module              MODULE
#   BUILD/data/MODULE/  the data directory the module reads (--deqp-archive-dir=BUILD/data)
#
# Then:
#   PF_DEQP_LIB=BUILD/lib cargo build -p yakogl-mali-panfrost --bin pf_deqp ...
# with --features report-es2 for gles2 and without it for gles3 (README.md
# gives the board's command line).
#
# --dry-run prints every step and runs none.
#
# Environment:
#   CTS        VK-GL-CTS clone that has the commit, with the external sources
#              its configure needs (fetch_sources.py; or only zlib, libpng,
#              spirv-tools, spirv-headers, glslang, jsoncpp, vulkansc-pcutil and amber
#              at fetch_sources.py's pins); never written to
#              (default <deps>/VK-GL-CTS)
#   TOOLCHAIN  MALI_DEQP_TOOLCHAIN (default <deps>/debian-trixie-arm64-cross)
#   BUILD      build tree (default <repo>/build/cts/pf-aarch64, --host
#              <repo>/build/cts/pf-host; for gles3 with -gles3 after it)
#   JOBS       parallel compile jobs (default 4)
# <deps> is the dependency layout, tools/cts/deps-env.sh --layout.
set -euo pipefail

HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../../.." && pwd)
me=pf-deqp-build
# One fact, one place: the T6's build names the commit.
CTS_COMMIT=$(sed -n 's/^CTS_COMMIT=\([0-9a-f]\{40\}\)$/\1/p' "$REPO/tools/cts/mali-deqp-build.sh")
[ -n "$CTS_COMMIT" ] || { echo "$me: no CTS_COMMIT= line in tools/cts/mali-deqp-build.sh" >&2; exit 1; }
PATCHES=("$REPO/tools/cts/cts-yakogl-target.patch" "$HERE/deqp/cts-yakogl-static.patch")

host=0 dry=0 module=gles2
while [ $# -gt 0 ]; do
	case $1 in
	--host) host=1; shift ;;
	--module)
		case ${2:-} in
		gles2 | gles3) module=$2; shift 2 ;;
		*) echo "$me: --module takes gles2 or gles3" >&2; exit 2 ;;
		esac
		;;
	--dry-run) dry=1; shift ;;
	-h | --help) sed -n '5,57p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
	*) echo "$me: unknown argument '$1'" >&2; sed -n '8p' "$0" | sed 's/^# \{0,1\}//' >&2; exit 2 ;;
	esac
done

# the module's package entry (modules/gles2/tes2TestPackageEntry.cpp) and the
# default build tree's suffix
entry=tes${module#gles}TestPackageEntry suffix=
[ "$module" = gles2 ] || suffix=-$module

deps=$("$REPO/tools/cts/deps-env.sh" --layout)
CTS=${CTS:-$deps/VK-GL-CTS}
TOOLCHAIN=${TOOLCHAIN:-$deps/debian-trixie-arm64-cross}
if [ "$host" = 1 ]; then
	BUILD=${BUILD:-$REPO/build/cts/pf-host$suffix}
	triple=$(rustc -vV | sed -n 's/^host: //p')
else
	BUILD=${BUILD:-$REPO/build/cts/pf-aarch64$suffix}
	triple=aarch64-unknown-linux-gnu
fi
JOBS=${JOBS:-4}

run() {
	printf '+'
	printf ' %q' "$@"
	printf '\n'
	[ "$dry" = 1 ] || "$@"
}
step() { printf '== %s\n' "$*"; }

[ "$dry" = 0 ] || echo "$me: --dry-run: the steps below are printed, none is run"
echo "$me: cts=$CTS_COMMIT CTS=$CTS BUILD=$BUILD target=$triple module=$module"

# --- 1. the compilers -----------------------------------------------------------
step "1. the compilers"
if [ "$host" = 1 ]; then
	cc=${CC:-cc} cxx=${CXX:-c++} ar=ar
else
	cc=$TOOLCHAIN/bin/aarch64-linux-gnu-gcc cxx=$TOOLCHAIN/bin/aarch64-linux-gnu-g++
	ar=$TOOLCHAIN/bin/aarch64-linux-gnu-ar
	if [ "$dry" = 0 ] && [ ! -x "$cxx" ]; then
		echo "$me: no $cxx: tools/cts/deps-env.sh --build --board nanopc_t6 MALI_DEQP_TOOLCHAIN makes it" >&2
		exit 1
	fi
fi
echo "c=$cc c++=$cxx"

# --- 2. a private CTS copy with both patches ------------------------------------
step "2. VK-GL-CTS $CTS_COMMIT with the two patches in $BUILD/cts"
if [ "$dry" = 0 ]; then
	git -C "$CTS" cat-file -e "$CTS_COMMIT^{commit}" 2>/dev/null || {
		echo "$me: $CTS has no VK-GL-CTS commit $CTS_COMMIT (tools/cts/mali-deqp-build.sh says how to make the clone)" >&2
		exit 1
	}
	for n in zlib libpng spirv-tools spirv-headers glslang jsoncpp vulkansc-pcutil amber; do
		[ -d "$CTS/external/$n/src" ] || {
			echo "$me: $CTS has no external/$n/src (external/fetch_sources.py, or README.md's packages)" >&2
			exit 1
		}
	done
fi
sum=$(cat "${PATCHES[@]}" | sha256sum | cut -c1-64)
if [ "$(cat "$BUILD/cts/.yakogl-patch" 2>/dev/null)" != "$sum" ]; then
	run rm -rf "$BUILD/cts" "$BUILD/build"
	run mkdir -p "$BUILD"
	run git clone -q --shared --no-checkout "$CTS" "$BUILD/cts"
	run git -C "$BUILD/cts" checkout -q --detach "$CTS_COMMIT"
	# the clone's fetched external sources, linked in (as mali-deqp-build.sh does)
	for d in "$CTS"/external/*/src; do
		[ -d "$d" ] || continue
		n=$(basename "$(dirname "$d")")
		run mkdir -p "$BUILD/cts/external/$n"
		run ln -s "$d" "$BUILD/cts/external/$n/src"
	done
	for p in "${PATCHES[@]}"; do run git -C "$BUILD/cts" apply "$p"; done
	[ "$dry" = 1 ] || echo "$sum" > "$BUILD/cts/.yakogl-patch"
fi

# --- 3. configure and build the libraries ---------------------------------------
step "3. configure and build deqp-$module's libraries and objects in $BUILD/build"
tc=()
if [ "$host" = 0 ]; then
	tcfile=$BUILD/toolchain-trixie-aarch64.cmake
	tc=(-DCMAKE_TOOLCHAIN_FILE="$tcfile")
	if [ "$dry" = 1 ]; then
		echo "+ write $tcfile (as tools/cts/mali-deqp-build.sh writes it)"
	else
		mkdir -p "$BUILD"
		cat > "$tcfile.new" <<EOF
# Generated by tools/mali/panfrost/deqp-build.sh: Debian trixie's arm64 cross toolchain.
set(CMAKE_SYSTEM_NAME      Linux)
set(CMAKE_SYSTEM_PROCESSOR aarch64)
set(CMAKE_C_COMPILER   "$TOOLCHAIN/bin/aarch64-linux-gnu-gcc")
set(CMAKE_CXX_COMPILER "$TOOLCHAIN/bin/aarch64-linux-gnu-g++")
set(CMAKE_AR     "$TOOLCHAIN/bin/aarch64-linux-gnu-ar"     CACHE FILEPATH "ar")
set(CMAKE_RANLIB "$TOOLCHAIN/bin/aarch64-linux-gnu-ranlib" CACHE FILEPATH "ranlib")
set(CMAKE_STRIP  "$TOOLCHAIN/bin/aarch64-linux-gnu-strip"  CACHE FILEPATH "strip")
set(CMAKE_SYSROOT "$TOOLCHAIN")
set(CMAKE_FIND_ROOT_PATH "$TOOLCHAIN/usr/aarch64-linux-gnu" "$TOOLCHAIN")
set(CMAKE_FIND_ROOT_PATH_MODE_PROGRAM NEVER)
set(CMAKE_FIND_ROOT_PATH_MODE_LIBRARY ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_INCLUDE ONLY)
set(CMAKE_FIND_ROOT_PATH_MODE_PACKAGE ONLY)
EOF
		if cmp -s "$tcfile.new" "$tcfile"; then rm "$tcfile.new"; else mv "$tcfile.new" "$tcfile"; fi
	fi
else
	tc=(-DCMAKE_C_COMPILER="$cc" -DCMAKE_CXX_COMPILER="$cxx")
fi
run cmake -S "$BUILD/cts" -B "$BUILD/build" -G Ninja "${tc[@]}" \
	-DCMAKE_BUILD_TYPE=Release \
	-DDEQP_TARGET=yakogl-static \
	-DGLES_ALLOW_DIRECT_LINK=ON \
	-DYAKOGL_INCLUDE_DIR="$REPO/include" \
	-DDEQP_DISABLE_VK_VIDEO_TESTS=ON \
	-DYAKOGL_DEQP_GLES3="$([ "$module" = gles3 ] && echo ON || echo OFF)" \
	-DSELECTED_BUILD_TARGETS=deqp-$module
# The program's own link would fail (YakoGL is not here): what it links is
# built, and its command line is read back from Ninja.
objs=(modules/$module/CMakeFiles/deqp-$module.dir/__/__/framework/platform/tcuMain.cpp.o
	modules/$module/CMakeFiles/deqp-$module.dir/$entry.cpp.o)
run ninja -C "$BUILD/build" -j"$JOBS" deqp-$module-package deqp-$module-data tcutil-platform "${objs[@]}"

# --- 4. the libraries pf_deqp links ---------------------------------------------
step "4. $BUILD/lib from deqp-$module's link command"
lib=$BUILD/lib
if [ "$dry" = 1 ]; then
	echo "+ ninja -C $BUILD/build -t commands deqp-$module | tail -1  -> objects, archives, -l flags"
	echo "+ tcuMain.cpp compiled again by its own command with -Dmain=pf_deqp_main; $ar: libpf_deqp_main.a, libpf_deqp.a (MRI script)"
	echo "+ write $lib/libs, $lib/target ($triple), $lib/module ($module)"
else
	cmd=$(ninja -C "$BUILD/build" -t commands deqp-$module | tail -1)
	case $cmd in *" -o modules/$module/deqp-$module "*) ;;
	*) echo "$me: the last command for deqp-$module is not its link: $cmd" >&2; exit 1 ;;
	esac
	rm -rf "$lib.part"
	mkdir -p "$lib.part"
	# tcuMain.cpp's main becomes pf_deqp_main: its own compile command
	# (Ninja's), with the object put in lib.part and the name defined
	main_cmd=$(ninja -C "$BUILD/build" -t commands "${objs[0]}" | tail -1)
	main_cmd=${main_cmd//"${objs[0]}"/$lib.part/tcuMain.o}
	(cd "$BUILD/build" && eval "$main_cmd -Dmain=pf_deqp_main")
	rm -f "$lib.part/tcuMain.o.d"
	cp "$BUILD/build/${objs[1]}" "$lib.part/$entry.o"
	"$ar" crs "$lib.part/libpf_deqp_main.a" "$lib.part/tcuMain.o" "$lib.part/$entry.o"
	rm "$lib.part/tcuMain.o" "$lib.part/$entry.o"
	mri="CREATE $lib.part/libpf_deqp.a"
	: > "$lib.part/libs"
	# shellcheck disable=SC2086  # the link command's words
	for w in ${cmd#*&& }; do
		case $w in /*) f=$w ;; *) f=$BUILD/build/$w ;; esac
		case $w in
		*/tcuMain.cpp.o | */$entry.cpp.o) ;;
		*.o) mri="$mri"$'\n'"ADDMOD $f" ;;
		*.a) mri="$mri"$'\n'"ADDLIB $f" ;;
		-l* | /*.so | /*.so.*) echo "$w" >> "$lib.part/libs" ;; # a system library (the host's libpng, zlib)
		esac
	done
	printf '%s\nSAVE\nEND\n' "$mri" | "$ar" -M
	"$ar" s "$lib.part/libpf_deqp.a"
	echo "$triple" > "$lib.part/target"
	echo "$module" > "$lib.part/module"
	rm -rf "$lib"
	mv "$lib.part" "$lib"
	echo "$me: $lib: libpf_deqp.a $(stat -c %s "$lib/libpf_deqp.a") bytes, -l flags: $(paste -sd' ' "$lib/libs")"
fi

# --- 5. the data directory ------------------------------------------------------
step "5. the data directory $BUILD/data/$module"
run rm -rf "$BUILD/data"
run mkdir -p "$BUILD/data"
run cp -r "$BUILD/build/modules/$module/$module" "$BUILD/data/$module"
if [ "$dry" = 0 ]; then
	echo "$me: PF_DEQP_LIB=$lib; data $BUILD/data/$module ($(du -sk "$BUILD/data/$module" | cut -f1) KiB)"
fi
