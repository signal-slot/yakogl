#!/usr/bin/env bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The Slint sample's Rust archive for pf_slint (src/bin/pf_slint.rs), built as
# examples/slint/CMakeLists.txt builds it, its Rust runtime's symbols made
# local as the library's own archive's are (capi/assemble.cmake), so that it
# links beside pf_slint's std.
#
#   SLINT_NOSTD_DIR=<no_std slint tree> NOSTD_PATCH_DIR=<femtovg/glow forks> \
#   tools/mali/panfrost/slint-build.sh <out-dir> [--host]
#
# Without --host for aarch64 (aarch64-unknown-none, the image's own target).
# Then build pf_slint with PF_SLINT_LIB=<out-dir>/<target>. The fonts are
# tools/slint/replay/run.sh's: Noto Sans installed, or NOTO_SANS_DIR. It takes a
# nightly cargo with rust-src, as the image does.
set -euo pipefail

out=${1:?usage: slint-build.sh <out-dir> [--host]}
: "${SLINT_NOSTD_DIR:?the no_std Slint tree (examples/nostd/README.md)}"
: "${NOSTD_PATCH_DIR:?the no_std femtovg/ and glow/ forks}"
repo=$(cd "$(dirname "$0")/../../.." && pwd)
sample="$repo/examples/slint"
target=aarch64-unknown-none
flags="-C target-cpu=cortex-a53"
if [ "${2:-}" = --host ]; then
	target=$(rustc -vV | sed -n 's/^host: //p')
	flags=
fi
# LLVM's binutils read both targets: the PATH's, or rustup's llvm-tools.
tools=$(command -v llvm-objcopy || find "$(rustc --print sysroot)/lib/rustlib" -name llvm-objcopy)
[ -n "$tools" ] || { echo "slint-build.sh: no llvm-objcopy (rustup component add llvm-tools)" >&2; exit 2; }
tools=$(dirname "${tools%%$'\n'*}")

mkdir -p "$out/crate" "$out/$target"
out=$(cd "$out" && pwd)
sed -e "s#@CARGO_SRC@#$sample/rust#g" -e "s#@SLINT_CHECK_DIR@#$sample/check#g" \
	-e "s#@SLINT_NOSTD_DIR@#$SLINT_NOSTD_DIR#g" -e "s#@NOSTD_PATCH_DIR@#$NOSTD_PATCH_DIR#g" \
	"$sample/rust/Cargo.toml.in" > "$out/crate/Cargo.toml"
cp "$sample/rust/Cargo.lock" "$out/crate/Cargo.lock"
echo "pf_slint" > "$out/build-inputs.txt"
if [ -n "${NOTO_SANS_DIR:-}" ]; then
	export SLINT_FONT_PATH="$NOTO_SANS_DIR/NotoSans-Light.ttf:$NOTO_SANS_DIR/NotoSans-Regular.ttf:$NOTO_SANS_DIR/NotoSans-SemiBold.ttf"
fi
SLINT_UI_FILE="$sample/ui/cluster.slint" \
	CLUSTER_LAYOUT_DIR="$repo/driver/samples/zephyr/cluster/ui/1024x600" \
	SLINT_BUILD_INPUTS_FILE="$out/build-inputs.txt" \
	CARGO_TARGET_DIR="$out/target" RUSTFLAGS="$flags" \
	cargo build --release --locked -Z build-std=core,alloc --target "$target" \
	--manifest-path "$out/crate/Cargo.toml"
cmake -DRUST_LIB="$out/target/$target/release/libslint_sample.a" \
	-DOUTPUT="$out/$target/libpf_slint_sample.a" -DLTO_MEMBER=slint_sample \
	-DAR="$tools/llvm-ar" -DNM="$tools/llvm-nm" -DOBJCOPY="$tools/llvm-objcopy" \
	-P "$repo/capi/assemble.cmake"
echo "slint-build.sh: PF_SLINT_LIB=$out/$target"
