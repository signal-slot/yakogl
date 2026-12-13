#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The V3D job builder's and textures' byte-for-byte checks against Mesa
# (tools/v3d/tex_check.c, cl_golden.c, job_check.c). Nothing but the repo is
# needed: the Mesa sources vendored in third_party/mesa-26.2.1 are built
# into build/v3d-check/mesa/ by tools/v3d/mesa_ref.sh (the `build` row).
# MESA_V3D_TREE, a Mesa tree with build-v3d (tools/v3d/README.md), compares
# against that tree instead: then there is no reference build row
# (`plan-if: --reference`). Set and not a built Mesa tree, the three checks
# are one gap naming MESA_V3D_TREE: the tex_check row's (--probe), and the
# other two are not planned (`plan-if: --tree`). The host C checks that need
# no Mesa build are rows of the check.rows files beside them.
#
# driver/src/v3d includes Mesa's generated packers and Mesa's texture tiling
# (driver/src/v3d/generated/, what Mesa's generators make), which include
# the Mesa headers vendored unmodified in third_party/.
#
# tex_check: the textures are run against Mesa, not only compiled: layout,
# tiling, glTexSubImage2D boxes, the format table, every GL ES 2.0 sampler
# and the P0/P1 words (tools/v3d/tex_check.sh builds it into
# build/v3d-check/). The row also requires the result line itself, so a run
# that printed no count cannot pass.
#
# cl_golden (v3d_cl.h's checked packers against the packers of Mesa's own
# build, which cl_golden_mesa.c compiles apart) and job_check (the job
# builder through Mesa's CLE decoder) against the same tree, each built
# with the command in its own header comment, into build/v3d-check/.
# job_check writes a Mesa log file into TMPDIR, so TMPDIR is under build/.
# Each row requires the program's own "N <what> run (planned N), 0 failed".
# gate-row: row: build   v3d mesa reference (tools/v3d/mesa_ref.sh)
# gate-row: run: tools/gate/rows/v3d-mesa.sh build
# gate-row: plan-if: tools/gate/rows/v3d-mesa.sh --reference
# gate-row: scope: v3d
# gate-row: uses: w:v3d-mesa
#
# gate-row: row: run     v3d tex_check (against Mesa 26.2.1)
# gate-row: run: tools/gate/rows/v3d-mesa.sh tex_check
# gate-row: gap-unless: tools/gate/rows/v3d-mesa.sh --probe
# gate-row: scope: v3d
# gate-row: uses: w:v3d-mesa
# gate-row: reads: driver/src/v3d/** third_party/mesa-26.2.1/include/**
# gate-row:   third_party/mesa-26.2.1/src/broadcom/** third_party/mesa-26.2.1/src/c11/**
# gate-row:   third_party/mesa-26.2.1/src/compiler/* third_party/mesa-26.2.1/src/gallium/**
# gate-row:   third_party/mesa-26.2.1/src/util/* third_party/mesa-26.2.1/src/util/*/u_format.h
# gate-row:   third_party/mesa-26.2.1/src/util/*/u_format.yaml
# gate-row:   third_party/mesa-26.2.1/src/util/*/u_format_parse.py
# gate-row:   third_party/mesa-26.2.1/src/util/*/u_formats.h
# gate-row:   third_party/mesa-26.2.1/src/util/*/u_perfetto.h tools/v3d/* tools/v3d/mesa-stub/**
#
# gate-row: row: run     v3d cl_golden (against Mesa 26.2.1)
# gate-row: run: tools/gate/rows/v3d-mesa.sh cl_golden
# gate-row: plan-if: tools/gate/rows/v3d-mesa.sh --tree
# gate-row: scope: v3d
# gate-row: uses: w:v3d-mesa
# gate-row: reads: driver/src/v3d/* driver/src/v3d/generated/* third_party/mesa-26.2.1/include/*
# gate-row:   third_party/mesa-26.2.1/src/broadcom/cle/** third_party/mesa-26.2.1/src/util/*
# gate-row:   tools/v3d/*
#
# gate-row: row: run     v3d job_check (against Mesa 26.2.1)
# gate-row: run: tools/gate/rows/v3d-mesa.sh job_check
# gate-row: plan-if: tools/gate/rows/v3d-mesa.sh --tree
# gate-row: scope: v3d
# gate-row: uses: w:v3d-mesa
# gate-row: reads: driver/src/v3d/** third_party/mesa-26.2.1/include/**
# gate-row:   third_party/mesa-26.2.1/src/broadcom/cle/**
# gate-row:   third_party/mesa-26.2.1/src/broadcom/clif/**
# gate-row:   third_party/mesa-26.2.1/src/broadcom/common/** third_party/mesa-26.2.1/src/util/*
# gate-row:   third_party/mesa-26.2.1/src/util/format/** tools/v3d/*
set -u
tree=${MESA_V3D_TREE:-}
inc=(-Idriver/src/v3d -Idriver/src/v3d/generated -Ithird_party/mesa-26.2.1/src/broadcom
  -Ithird_party/mesa-26.2.1/src -Ithird_party/mesa-26.2.1/include)
# mesa_run <name> <what> <cc arguments, without -o>
mesa_run() {
  local name=$1 what=$2 out status
  shift 2
  local dir=build/v3d-check
  mkdir -p "$dir/tmp" || return 1
  if ! "$@" -o "$dir/$name" >"$dir/$name.build.log" 2>&1; then
    tail -20 "$dir/$name.build.log"
    return 1
  fi
  out=$(TMPDIR="$PWD/$dir/tmp" "$dir/$name" 2>&1)
  status=$?
  grep -m20 -E "FAIL|$what run" <<<"$out"
  [ "$status" -eq 0 ] || return 1
  printf '%s\n' "$out" |
    grep -qE "^$name: ([0-9]+) $what run \(planned \1\), 0 failed\$" || {
    echo "$name exited 0 without its result line"
    return 1
  }
}
case "${1-}" in
--reference)
  # the reference build's row exists when no other tree is named
  [ -z "$tree" ]
  ;;
--tree)
  # a row that compares exists unless the named tree has no build
  [ -z "$tree" ] || [ -d "$tree/build-v3d" ]
  ;;
--probe)
  [ -z "$tree" ] || [ -d "$tree/build-v3d" ] && exit 0
  echo "v3d tex_check, cl_golden, job_check: MESA_V3D_TREE='$tree' has no build-v3d (see tools/v3d/README.md; unset MESA_V3D_TREE for the reference build): the V3D texture and CL packers were NOT compared with Mesa"
  exit 1
  ;;
build) exec tools/v3d/mesa_ref.sh ;;
tex_check)
  out=$(tools/v3d/tex_check.sh 2>&1)
  status=$?
  grep -m20 -E 'FAIL|checks run|boxes stored|no Mesa tree|error' <<<"$out"
  if [ "$status" -ne 0 ]; then
    # No result line: the build stopped (the reference, the shim or the
    # link). The filter above keeps only `collect2: error`, so the end of
    # the whole output goes into the log: it names the file.
    grep -q 'checks run' <<<"$out" || printf '%s\n' "$out" | tail -n 20
    exit 1
  fi
  printf '%s\n' "$out" |
    grep -qE '^tex_check: ([0-9]+) checks run \(planned \1\), 0 failed$' || {
    echo "tex_check exited 0 without its result line"
    exit 1
  }
  ;;
cl_golden)
  if [ -z "$tree" ]; then
    mt=third_party/mesa-26.2.1
    mesa_run cl_golden cases \
      cc -O1 -std=c11 -D_GNU_SOURCE -DHAVE_ENDIAN_H -I"$mt/src" -I"$mt/include" \
      -I"$mt/src/broadcom" -Ibuild/v3d-check/mesa/gen "${inc[@]}" \
      tools/v3d/cl_golden.c tools/v3d/cl_golden_mesa.c -lm
  else
    mb=$tree/build-v3d
    mesa_run cl_golden cases \
      cc -O1 -std=c11 -D_GNU_SOURCE -DHAVE_ENDIAN_H -I"$tree/src" -I"$tree/include" \
      -I"$tree/src/broadcom" -I"$mb/src/broadcom" -I"$mb/src" "${inc[@]}" \
      tools/v3d/cl_golden.c tools/v3d/cl_golden_mesa.c -lm
  fi
  ;;
job_check)
  if [ -z "$tree" ]; then
    mt=third_party/mesa-26.2.1
    mesa_run job_check checks \
      cc -std=c11 -D_GNU_SOURCE -DHAVE_ENDIAN_H -I"$mt/src" -I"$mt/include" \
      -I"$mt/src/broadcom" -Ibuild/v3d-check/mesa/gen "${inc[@]}" \
      tools/v3d/job_check.c \
      driver/src/v3d/v3d_job.c driver/src/v3d/v3d_frame.c driver/src/v3d/v3d_tex.c driver/src/v3d/v3d_tiling_mesa.c \
      build/v3d-check/mesa/libmesa_ref.a -lexpat -lz -lm -lpthread
  else
    mb=$tree/build-v3d
    mesa_run job_check checks \
      cc -std=c11 -D_GNU_SOURCE -DHAVE_ENDIAN_H -I"$tree/src" -I"$tree/include" \
      -I"$tree/src/broadcom" -I"$mb/src/broadcom" -I"$mb/src" "${inc[@]}" \
      tools/v3d/job_check.c \
      driver/src/v3d/v3d_job.c driver/src/v3d/v3d_frame.c driver/src/v3d/v3d_tex.c driver/src/v3d/v3d_tiling_mesa.c \
      "$mb/src/broadcom/libbroadcom_v3d.a" "$mb/src/broadcom/cle/libbroadcom_cle.a" \
      "$mb/src/broadcom/libv3d_neon.a" "$mb/src/util/libmesa_util.a" \
      -lexpat -lz -lzstd -lm -lpthread
  fi
  ;;
*) echo "usage: tools/gate/rows/v3d-mesa.sh build|tex_check|cl_golden|job_check | --reference | --tree | --probe" >&2; exit 2 ;;
esac
