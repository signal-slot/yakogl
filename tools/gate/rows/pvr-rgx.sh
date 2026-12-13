#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The two rows that link the Rust PowerVR kernel side (yakogl-drivers,
# feature pvr) built into build/pvr-check/rgx-target, in this order in the
# rgx-target lane: rgxlayer_check reads it first, km_check last (it lists
# the directory as its own, row_private, for YAKOGL_CHECK_PRUNE=1).
#
# rgxlayer: the TI/Img DDK's RGXStart / RGXStop and firmware image loader
# (rgxstartstop.c, rgxfwimageutils.c, compiled through driver/compat exactly
# as the board's build does) on our rgxlayer (driver/rust, feature pvr, built
# for the host) with a recording register bus (tools/pvr/rgxlayer_check.c):
# every feature/erratum/value answer = the configuration headers, the image
# placement = the former loader's, and the start sequence's difference from
# the one the driver used before = tools/pvr/rgxstart/rgxstart.diff, the stop
# sequence = rgxstop.trace (tools/pvr/rgxstart/README.md explains each).
#
# km: the PowerVR kernel side in Rust (driver/rust/src/gpu/pvr: mem, mmu,
# ccb, freelist, fwinit, render; docs/source-form.md step 7): every layout
# number it uses against the vendored DDK headers (km_check pins ->
# pins_check, one _Static_assert each, plus the alignment-check table and
# the MH tag names), and its scenarios on a recording platform
# (tools/pvr/km/scenario.h) whose records must hash to
# tools/pvr/km/records.sha256: the records of the C it replaced
# (record_c.sh), fwinit-step7 for the DDK sizes (fwinit-step7.diff), and
# render-pr (the partial-render knob on, Rust only). tools/pvr/km/README.md
# explains each.
# gate-row: row: run     pvr rgxlayer_check (DDK RGXStart/RGXStop/image loader on the Rust rgxlayer)
# gate-row: run: tools/gate/rows/pvr-rgx.sh rgxlayer
# gate-row: scope: pvr drivers
# gate-row: uses: w:rgx-target
# gate-row: reads: Cargo.lock Cargo.toml capi/Cargo.toml driver/compat/* driver/rust/Cargo.toml
# gate-row:   driver/rust/include/** driver/rust/src/* driver/rust/src/board/*
# gate-row:   driver/rust/src/ffi/** driver/rust/src/firmware/** driver/rust/src/gpu/*
# gate-row:   driver/rust/src/gpu/pvr/* driver/rust/src/ip/* driver/rust/src/soc/*
# gate-row:   driver/samples/zephyr/boot_stage2/loader/Cargo.toml
# gate-row:   driver/tools/offsetof/ddk-cflags.sh driver/tools/pvrlab/runner/Cargo.toml
# gate-row:   examples/femtovg/check/Cargo.toml examples/slint/check/Cargo.toml
# gate-row:   examples/triangle-rust/Cargo.toml examples/triangle/** src/core/Cargo.toml
# gate-row:   src/mali/genxml/Cargo.toml src/shaderc/online/mali/isa/Cargo.toml
# gate-row:   third_party/ti-img-rogue-ddk-25.2/** tools/check_rustc_slot.py tools/gate/lib.sh
# gate-row:   tools/mali/panthor/Cargo.toml tools/precompile/Cargo.toml tools/pvr/**
# gate-row:   tools/yakogl-tools/Cargo.toml
#
# gate-row: row: run     pvr km_check (the Rust kernel side = the C it replaced; layouts = the DDK headers)
# gate-row: run: tools/gate/rows/pvr-rgx.sh km
# gate-row: scope: pvr drivers
# gate-row: uses: w:rgx-target
# gate-row: reads: Cargo.lock Cargo.toml capi/Cargo.toml driver/compat/* driver/rust/Cargo.toml
# gate-row:   driver/rust/include/** driver/rust/src/* driver/rust/src/board/*
# gate-row:   driver/rust/src/ffi/** driver/rust/src/firmware/** driver/rust/src/gpu/*
# gate-row:   driver/rust/src/gpu/pvr/* driver/rust/src/ip/* driver/rust/src/soc/*
# gate-row:   driver/samples/zephyr/boot_stage2/loader/Cargo.toml driver/src/*
# gate-row:   driver/tools/offsetof/ddk-cflags.sh driver/tools/pvrlab/runner/Cargo.toml
# gate-row:   examples/femtovg/check/Cargo.toml examples/slint/check/Cargo.toml
# gate-row:   examples/triangle-rust/Cargo.toml examples/triangle/** src/core/Cargo.toml
# gate-row:   src/mali/genxml/Cargo.toml src/shaderc/online/mali/isa/Cargo.toml
# gate-row:   third_party/ti-img-rogue-ddk-25.2/** tools/gate/lib.sh tools/mali/panthor/Cargo.toml
# gate-row:   tools/precompile/Cargo.toml tools/pvr/** tools/yakogl-tools/Cargo.toml
set -u
. tools/gate/lib.sh
a=build/pvr-check/rgx-target/debug/libyakogl_drivers.a

# The host's precompiled core names the personality routine, which the two
# harnesses define as `rust_eh_personality`. Recent nightlies name it
# v0-mangled (`_RNv..._7___rustc19rust_eh_personality`, the hash per
# toolchain): that name is linked to the harness's routine. $1: the archive.
eh_personality_alias() {
  local s
  s=$(nm -u "$1" 2>/dev/null | grep -oE '_R[0-9A-Za-z_]+rust_eh_personality$' | sort -u | head -1)
  [ -z "$s" ] || echo "-Wl,--defsym=$s=rust_eh_personality"
}

rgxlayer() {
  local out d=build/pvr-check/rgxlayer
  mkdir -p "$d" || return 1
  cargo build -q -p yakogl-drivers --features pvr --target-dir build/pvr-check/rgx-target || return 1
  # shellcheck disable=SC2046  # the flags are one word each
  cc -std=gnu11 -O1 -Wall -Wextra -Werror -DTEE_DDK $(driver/tools/offsetof/ddk-cflags.sh) \
    -Idriver/rust/include tools/pvr/rgxlayer_check.c driver/compat/pvr_rgxstartstop.c \
    driver/compat/pvr_rgxfwimageutils.c driver/compat/pvr_rgxlayer_log.c \
    driver/compat/pvr_rgxlayer_check.c "$a" $(eh_personality_alias "$a") \
    -o build/pvr-check/rgxlayer_check || return 1
  out=$(build/pvr-check/rgxlayer_check "$d") || { printf '%s\n' "$out" | tail -20; return 1; }
  printf '%s\n' "$out" |
    grep -qE '^rgxlayer_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
    echo "rgxlayer_check exited 0 without its result line"
    return 1
  }
  diff -u --label main-38438f4d.trace --label rgxstart.trace \
    tools/pvr/rgxstart/main-38438f4d.trace "$d/rgxstart.trace" > "$d/rgxstart.diff"
  cmp -s tools/pvr/rgxstart/rgxstart.diff "$d/rgxstart.diff" || {
    echo "RGXStart's sequence moved: its diff from the former one is not tools/pvr/rgxstart/rgxstart.diff"
    diff tools/pvr/rgxstart/rgxstart.diff "$d/rgxstart.diff" | head -20
    return 1
  }
  cmp -s tools/pvr/rgxstart/rgxstop.trace "$d/rgxstop.trace" || {
    echo "RGXStop's sequence moved"
    diff tools/pvr/rgxstart/rgxstop.trace "$d/rgxstop.trace" | head -20
    return 1
  }
}

km() {
  local out d=build/pvr-check/km s
  mkdir -p "$d" || return 1
  row_private build/pvr-check/rgx-target # this row is its last reader
  cargo build -q -p yakogl-drivers --features pvr --target-dir build/pvr-check/rgx-target || return 1
  # shellcheck disable=SC2046  # the flag is one word
  cc -std=gnu11 -O1 -Wall -Wextra -Werror -Idriver/rust/include -Itools/pvr/km -Idriver/src \
    tools/pvr/km/km_check.c "$a" $(eh_personality_alias "$a") \
    -o "$d/km_check" || return 1
  "$d/km_check" pins > "$d/rust_pins.h" || return 1
  # shellcheck disable=SC2046  # the flags are one word each
  cc -std=gnu11 -Wall -Wextra -Werror $(driver/tools/offsetof/ddk-cflags.sh) -I"$d" \
    tools/pvr/km/pins_check.c -o "$d/pins_check" || return 1
  out=$("$d/pins_check") || { printf '%s\n' "$out" | tail -20; return 1; }
  printf '%s\n' "$out" |
    grep -qE '^pins_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
    echo "pins_check exited 0 without its result line"
    return 1
  }
  for s in mem ccb; do
    "$d/km_check" "$s" > "$d/$s-674ea1cf.rec" || return 1
  done
  "$d/km_check" fwinit-former > "$d/fwinit-674ea1cf.rec" || return 1
  "$d/km_check" fwinit > "$d/fwinit-step7.rec" || return 1
  for s in render render-verbose; do
    "$d/km_check" "$s" > "$d/$s.rec" || return 1
    python3 tools/pvr/km/rec_normalize.py < "$d/$s.rec" > "$d/$s-674ea1cf.norm" || return 1
  done
  # render-pr: the partial-render knob on, Rust only (no C counterpart)
  "$d/km_check" render-pr > "$d/render-pr.rec" || return 1
  python3 tools/pvr/km/rec_normalize.py < "$d/render-pr.rec" > "$d/render-pr.norm" || return 1
  "$d/km_check" render-pr-zs > "$d/render-pr-zs.rec" || return 1
  python3 tools/pvr/km/rec_normalize.py < "$d/render-pr-zs.rec" > "$d/render-pr-zs.norm" || return 1
  cp tools/pvr/km/records.sha256 "$d/" || return 1
  (cd "$d" && sha256sum --quiet -c records.sha256) || {
    echo "a kernel-side record moved: tools/pvr/km/README.md says how to diff it against the C"
    return 1
  }
}

case "${1-}" in
rgxlayer | km) "$1" ;;
*) echo "usage: tools/gate/rows/pvr-rgx.sh rgxlayer|km" >&2; exit 2 ;;
esac
