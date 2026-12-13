#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
#   tools/cts/cts-selftest.sh [--list | --check <name>]
#
# Host-only checks of the tools/cts parsers on the fixtures of
# tools/cts/testdata/. No board, no GPU, no network. Each check says what it
# feeds in and what it expects, so a failure can be read rather than guessed
# at. The tools' own self-tests are gate rows of their own (each declares its
# row in its header); this script holds only the checks below.
#
# The gate runs each check as a row of its own (`--check <name>`, the names
# from `--list`: the check_<name> functions below), so that with the reads
# record a change reaches only the checks that read what it changed; without
# the board and image variables an operator's shell exports (no_board_env,
# tools/check.sh). When `--list` fails, the gate's one row is `--list`
# itself, red with its output.
# gate-row: row: tools   cts-selftest.sh check {}
# gate-row: run: no_board_env bash tools/cts/cts-selftest.sh --check {}
# gate-row: rows-from: bash tools/cts/cts-selftest.sh --list
# gate-row: reads: by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=.gitignore
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=Cargo.lock
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=Cargo.toml
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=build.rs
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=capi/Cargo.toml
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=docs/notes/mali-gles2-forecast.md
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=driver/compat/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=driver/rust/Cargo.toml
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=driver/rust/src/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=driver/rust/src/board/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=driver/samples/zephyr/boot_stage2/loader/Cargo.toml
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=driver/samples/zephyr/gl_test/Kconfig
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=driver/src/pvr/generated/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=driver/tools/kexec-zephyr/board_lock.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=driver/tools/kexec-zephyr/t6-uart-rfc2217.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=driver/tools/mp2-standalone/qemu/build-uboot.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=driver/tools/pvrlab/runner/Cargo.toml
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=driver/tools/uboot-mp2/qemu/build-uboot.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=driver/zephyr/Kconfig
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=examples/femtovg/check/Cargo.toml
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=examples/slint/check/Cargo.toml
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=examples/triangle-rust/Cargo.toml
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=examples/triangle/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=include/EGL/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=include/GLES2/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=include/GLES3/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/core/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/gl/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/mali/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/mali/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/msaa_hw/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/osal/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/pvr/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/shaderc/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/shaderc/online/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/shaderc/online/mali/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/shaderc/online/mali/isa/Cargo.toml
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/shaderc/online/powervr/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/shaderc/online/vivante/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/v3d/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=src/vivante/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tests/reference/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=third_party/mesa-26.2.1/src/imagination/csbgen/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=third_party/mesa-26.2.1/src/imagination/include/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/cts-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/allow.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/expected.json
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/*/Apache-2.0.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/*/BSD-3-Clause.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/*/GPL-2.0-only.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/*/MIT.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/*/gen.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/*/gen_mit.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/*/gen_up.h
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/*/up/UPSTREAM
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/*/up/bare.h
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/*/up/bsd.h
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/*/up/ok.h
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/*/up/spdx_bad.h
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/*/up/spdx_ok.h
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/LICENSES/Apache-2.0.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/ok.rs
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/*/license_audit/*/tree/up.patch
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/board-session-lib.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/board.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/*.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/*.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/*.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/*/2026-10-03-imx8mp-gles2-29460f96/results.tsv
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/*/imx8mp-gles3-sessions/*/cycles.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/*/imx8mp-gles3-sessions/*/results.tsv
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/*/imx8mp-gles3-sessions/*/verdicts.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/am62p-gles3-merge.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/am62p-gles3-tree.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/board-stage-dated-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/board-stage.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/check-deqp-images.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/check-gles3-tree.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/check-imx8mp-gles3-tree.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/check-pi4-gles3-log.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/common-images-fw-blob-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/common-images.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/common-tally.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/cts-refusals.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/cts-yakogl-target.patch
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/deps.toml
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/deqp-tree-images.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/deqp-uart-tally.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/es2-accepted.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/es2-tree-gate-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/es2-tree-gate.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/gles2-mustpass.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/gles3-mustpass.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/gles3-notpass.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/gles3-rerun-rows-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/gles3-rerun-rows.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/gles3-triage-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/gles3-triage.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/glmark2-fb.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/glmark2-log-check-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/glmark2-log-check.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/glmark2-mipmap-edge-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/glmark2-mipmap-edge.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/glmark2-ms-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/glmark2-ms.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/glmark2-picdiff.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/glmark2-pictures.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/glmark2-results-row-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/glmark2-results-row.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx8mp-console-scan-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx8mp-console-scan.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx8mp-full-tree.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx8mp-gles3-board.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx8mp-gles3-campaign.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx8mp-gles3-gen-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx8mp-gles3-gen.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx8mp-gles3-merge-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx8mp-gles3-merge.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx8mp-gles3-pipeline-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx8mp-gles3-preflight-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx8mp-gles3-report-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx8mp-gles3-report.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx8mp-gles3-tree.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx8mp-gles3-wrap-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/imx95-deqp-images.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mali-deqp-build-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mali-deqp-build.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mali-deqp-e2e-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mali-deqp-run.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mali-deqp-tally.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mali-gles2-tree.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mali-rerun-e2e-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mali-rerun-tree-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mali-rerun-tree.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mali-slice-readme-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mali-slice-readme.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mali-slice-redact-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mali-slice-redact.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mip3-ab-verdict-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mip3-ab-verdict.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mip3-deqp-diff-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/mip3-deqp-diff.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/pi4-console-scan.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/pi4-gles3-acceptance-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/pi4-gles3-preflight-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/pi4-gles3-tree.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/pi4-session-readme.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/pi4-session-tally-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/pi4-session-tally.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/pr-configs/*.conf
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/pr-verdict.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/t6-console-pty.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/t6-console-row-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/t6-console-row.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/t6-deqp-images.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/t6-deqp-run-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/*.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/README.md
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/by-message.qpa
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/common-tally/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/deqp-config/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/gles3-notpass-pi4/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/gles3-notpass-pi4/bad/commit/README.md
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/gles3-notpass-pi4/bad/dup/README.md
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/gles3-notpass-pi4/bad/empty/README.md
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/gles3-notpass-pi4/bad/resplit-twice/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/gles3-notpass-pi4/bad/unknown/README.md
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/gles3-notpass-pi4/cut/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/gles3-notpass-pi4/s1-lo/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/gles3-notpass-pi4/s1-lo/A1.console.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/gles3-notpass-pi4/s1-lo/README.md
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/gles3-notpass-pi4/s2-hi/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/gles3-notpass-pi4/superseded/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/gles3-notpass/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/gles3-triage/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-clean.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-failed-then-fps.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-glued-header.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-ms/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-ms/*.expected
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-ms/*.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-ms/pass-am62p.cells
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-ms/pass-am62p.expected
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-ms/pass-imx8mp.cells
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-ms/pass-imx8mp.expected
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-ms/pass-pi4.cells
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-ms/pass-pi4.expected
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-ms/pass-split.cells
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-ms/pass-split.expected
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-results-row/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-speed-a.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-speed-b.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-speed-late-a.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-speed-late-b.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/glmark2-twice-before-frame.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/imx8mp-gles3-report/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/imx8mp-pages/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-deqp-build/deps-env.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-deqp-build/mustpass.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-deqp-e2e/doc.md.in
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-deqp-e2e/mustpass.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-deqp-e2e/tree.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-deqp-run/bin/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-deqp-run/board-bin/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-deqp-run/fixture-build/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-deqp/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-deqp/good/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-fail-triage/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-rerun-e2e/*
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-rerun-e2e/*/results.tsv
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-rerun-tree/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-slice-readme/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mali-slice-redact/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mip3-ab/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/mip3-deqp-diff/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/pi4-console-scan/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/pi4-gles3-report/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/pi4-session-readme/cut/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/pi4-session-tally-rounds/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/refusals/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/tree-diff/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/testdata/tree-diff/*.txt
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/tree-diff-selftest.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/tree-diff.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/cts/x2-ping/ping
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/gate/rows/licence-audit.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/license_audit.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/mali/panthor/Cargo.toml
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/mali/panthor/board-profile.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/precompile/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/rpi5/boot-config.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/selftest_checks.py
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/selftest_checks.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/shaders/internal/es/fbload.frag
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/testdata/license_audit/**
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/uboot-netboot-lib.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/vivante/mesa-etna-build.sh
# gate-row:   by_message,deqp_config,gles3_tables,glmark2_ms,gm_mem_remark,gm_pages,gm_pictures,gm_rare_shapes,gm_row,gm_speed,mali_gles2_tree,refusals=tools/yakogl-tools/**
set -u

HERE=$(dirname "$0")
fail=0
ok()  { printf '  ok    %s\n' "$1"; }
bad() { printf '  FAIL  %s\n' "$1"; fail=$((fail + 1)); }

# The helpers the checks share.
conf_ok() { # <fixture> [extra args]: the resolved config must pass the check
    local f=$1; shift
    if cout=$(python3 "$HERE/check-deqp-images.py" --config "$CONF_DIR/$f" "$@" 2>&1); then
        ok "config $f: a conformance image passes"
    else
        bad "config $f: should pass; the check said: $cout"
    fi
}
conf_bad() { # <fixture> <symbol> [extra args]: must fail, naming the symbol
    local f=$1 sym=$2; shift 2
    cout=$(python3 "$HERE/check-deqp-images.py" --config "$CONF_DIR/$f" "$@" 2>&1)
    if [ $? -eq 0 ]; then
        bad "config $f: should FAIL, but the check passed it"
    elif grep -q "$sym" <<<"$cout"; then
        ok "config $f: refused, the message names $sym"
    else
        bad "config $f: failed but did not name $sym; said: $cout"
    fi
}
gm_dir() { # <fixture> <subdir>: a Pi 4 GM run directory whose console is the fixture and the record
    local d=$gmtmp/$2/20261004-1520-GM-d0932b24
    mkdir -p "$d"
    printf 'board=pi4\nboot=tryboot\nname=glmark2\nprobe=0\nimage=zephyr.bin\nimage_sha256=d0932b243a844247\nimage_build=YAKOGL_SAMPLE_TREE=42bd90ff\nt_reboot=100\nt_back=417\nback=1\n' > "$d/meta.txt"
    { cat "$HERE/testdata/glmark2-$1.txt"; echo "15:47:01 yk-record: 594b1201 fc3f00b7 2184003f 03200258"; } > "$d/console.txt"
    echo "$d"
}
pic_dir() { # <fixture>: a Pi 4 GM run directory whose console is the fixture and the round-3 record
    local d=$pictmp/$1/20261004-1520-GM-d0932b24
    mkdir -p "$d"
    printf 'board=pi4\nboot=tryboot\nname=glmark2\nprobe=0\nimage=zephyr.bin\nimage_sha256=d0932b243a844247\nimage_build=YAKOGL_SAMPLE_TREE=42bd90ff\nt_reboot=100\nt_back=417\nback=1\n' > "$d/meta.txt"
    { cat "$HERE/testdata/glmark2-picture-$1.txt"; echo "15:47:01 yk-record: 594b1201 fc3f00b7 2184003f 03200258"; } > "$d/console.txt"
    echo "$d"
}
pic_row() { # <fixture>: the pi4 row output against the test table
    COMMON_TALLY_PICTURES="$pictab" python3 "$HERE/common-tally.py" pi4 --row "GM=$(pic_dir "$1")" 2>&1
}
pic_expect() { # <name> <output> <wanted line>...
    local name=$1 out=$2 want
    shift 2
    for want in "$@"; do
        case "$out" in
            *"$want"*) ok   "pictures $name: reports \"$want\"" ;;
            *)         bad  "pictures $name: MISSING \"$want\"" ;;
        esac
    done
}
pg_expect() { # <name> <output> <wanted text>...
    local name=$1 out=$2 want
    shift 2
    for want in "$@"; do
        case "$out" in
            *"$want"*) ok   "pages $name: reports \"$want\"" ;;
            *)         bad  "pages $name: MISSING \"$want\"" ;;
        esac
    done
}
gmscase() {
    local name=$1 file=$2 want=$3 word=$4 out rc
    out=$(python3 -I "$GMS" "$GMD/$file" 2>&1)
    rc=$?
    if [ "$rc" -eq "$want" ] && grep -q -- "$word" <<<"$out"; then
        ok "$name: exit $rc, output has '$word'"
    else
        bad "$name: exit $rc (want $want), output lacks '$word'"
        printf '%s\n' "$out" | sed 's/^/        | /'
    fi
}

check_refusals() {
echo
# cts-refusals.py parses the message format with a token
#
# dEQP escapes the token's quotes in `'<tok>' :` as `&apos;`; a pattern that
# stops at `&` leaves the tool silently empty rather than failing. This uses
# the fixtures in testdata/refusals/ (its own directory: a .qpa of another
# tool's fixtures must not move these counts).
echo
echo "== cts-refusals.py on the tokened format (testdata/refusals)"
rout=$(python3 "$HERE/cts-refusals.py" --cases 1 "$HERE/testdata/refusals" 2>&1)
for want in "assignment to this is not lowered yet" \
            "the code generator refused this fragment shader: Select(OutOfScratch)" \
            "on cases dEQP FAILED (real gaps)        : 4" \
            "on cases dEQP NOT SUPPORTED (excused)   : 1" \
            "on cases dEQP PASSED (correct refusals) : 1" \
            "Usc(Record(MatrixAttrib { index: 0 }))" \
            "no implicit conversion in GLSL ES 1.00"; do
    case "$rout" in
        *"$want"*) ok   "refusals: reports \"$want\"" ;;
        *)         bad  "refusals: MISSING \"$want\"" ;;
    esac
done
# the per-construct split: one message, two tokens
if grep -qE '^ +1 +\.$' <<<"$rout" &&
   grep -qE '^ +1 +\[\]$' <<<"$rout"; then
    ok  "refusals: splits one message by construct (. and [])"
else
    bad "refusals: did NOT split by construct -- the token was lost again"
fi
}
check_deqp_config() {
echo
# check-deqp-images.py --config on fixture .config files
#
# The dEQP image builders (am62p-deqp-images.sh, pi4-deqp-images.sh,
# imx8mp-deqp-build.sh) run check-deqp-images.py --config on the
# zephyr/.config each build writes and mark an image that fails it
# (rc=not-conformance). That post-build check had never run: the workers
# have no Zephyr build. These fixtures are resolved configurations in the
# form a build writes them -- CONFIG_X=value lines, a disabled bool as
# "# CONFIG_X is not set", ints and strings always present -- one good per
# board plus the ms4 image, and one bad per rule --config enforces. A bad
# fixture must fail with a message naming the offending symbol, so a real
# board failure reads as the config line that caused it.
echo
echo "== check-deqp-images.py --config on fixture .config files (testdata/deqp-config)"
CONF_DIR=$HERE/testdata/deqp-config
conf_ok  am62p-sweep.config
conf_ok  am62p-ms4.config --ms4
conf_ok  imx8mp-sweep.config
conf_ok  pi4-sweep.config
conf_bad bad-compiler-missing.config YAKOGL_SHADERC_ONLINE
conf_bad bad-shaderc-offline.config YAKOGL_SHADERC_OFFLINE
conf_bad bad-precompiled-only.config YAKOGL_SHADERC_PRECOMPILED_ONLY
conf_bad bad-precompiled-tier.config YAKOGL_PRECOMPILED_SHADERS
conf_bad bad-report-es3.config YAKOGL_REPORT_ES2
conf_bad bad-gles3-report.config DEQP_REPORT_ES2
conf_ok  am62p-gles3.config --gles3
conf_bad bad-gles3-report.config YAKOGL_REPORT_ES2 --gles3
conf_bad am62p-sweep.config YAKOGL_REPORT_ES2 --gles3
conf_bad bad-sweep-ms4-name.config DEQP_GL_CONFIG_NAME
conf_bad bad-ms4-name-missing.config DEQP_GL_CONFIG_NAME --ms4
# the dEQP-GLES3 image (pi4-deqp-images.sh DEQP_MODULE=gles3 checks with
# --gles3): both REPORT_ES2 symbols off passes there and fails the GLES2 rule;
# a GLES2 sweep image judged as GLES3 fails naming REPORT_ES2
conf_ok  pi4-gles3-sweep.config --gles3
conf_bad pi4-gles3-sweep.config YAKOGL_REPORT_ES2
conf_bad pi4-sweep.config REPORT_ES2 --gles3
}
check_gles3_tables() {
echo
# check-gles3-tree.py: every GLES3 mustpass case once per table
#
# The dEQP-GLES3 tables (am62p-gles3-tree.txt, pi4-gles3-tree.txt,
# imx8mp-gles3-tree.txt) are split by hand to fit each board's watchdog
# window, and a split by hand drops or doubles a case easily. The checker's self-test
# covers its rules; the three tables must then each select the 42,810 cases of
# gles3-mustpass.txt exactly once (the same three check-deqp-images.py's repo
# rule 6 reads).
echo
echo "== check-gles3-tree.py: self-test, then the GLES3 tables against gles3-mustpass.txt"
if python3 -I "$HERE/check-gles3-tree.py" --self-test > /dev/null 2>&1; then
    ok "check-gles3-tree.py --self-test"
else
    bad "check-gles3-tree.py --self-test failed: $(python3 -I "$HERE/check-gles3-tree.py" --self-test 2>&1 | grep FAIL)"
fi
for t in am62p-gles3-tree.txt pi4-gles3-tree.txt imx8mp-gles3-tree.txt; do
    gout=$(python3 -I "$HERE/check-gles3-tree.py" "$HERE/$t" 2>&1)
    grc=$?
    gline=$(printf '%s\n' "$gout" | grep '^check-gles3-tree: ')
    if [ "$grc" -eq 0 ] && grep -q ' 42810 matched once, 0 not matched, 0 matched more than once, 0 empty images$' <<<"$gline"; then
        ok "$t: ${gline#check-gles3-tree: }"
    else
        bad "$t: rc $grc; $(grep -m3 -E 'FAIL|^check-gles3-tree: ' <<<"$gout" | paste -sd';' -)"
    fi
done
}
check_by_message() {
# cts-summary.py --by-message tallies failures by their detail
#
# host-deqp-run.sh writes this tally into every run's summary.txt. The
# fixture (testdata/by-message.qpa, a batch log as deqp writes it) holds one
# Pass and three Fail: two whose details differ only in the shader line
# `0:<n>:`, which must fold into one row, and one other. cts-summary.py reads
# .qpa with the CTS's own log parser, so this needs a VK-GL-CTS checkout
# ($CTS) and is skipped without one.
echo
echo "== cts-summary.py --by-message (testdata/by-message.qpa)"
if [ -f "${CTS:-$HOME/com/github/KhronosGroup/VK-GL-CTS}/scripts/log/log_parser.py" ]; then
    sout=$(python3 "$HERE/cts-summary.py" --by-message 5 --list-failures 0 \
        "$HERE/testdata/by-message.qpa" 2>&1)
    for want in "failures by message (2 distinct, 3 cases):" \
                "       2  Compile failed: 0:N: not lowered yet" \
                "       1  Got invalid error"; do
        case "$sout" in
            *"$want"*) ok   "by-message: reports \"$want\"" ;;
            *)         bad  "by-message: MISSING \"$want\"" ;;
        esac
    done
else
    echo "  skip  no VK-GL-CTS log parser under \$CTS"
fi
}
check_gm_row() {
echo
# common-tally.py judges the GM row per scene (testdata/glmark2-*)
#
# A GLMARK2 record says how many scenes ran, not whether they drew right:
# terrain's "GL error 0x502 in glGenerateMipmap", refract's refused
# depth-pass draw and the Pi 4's "out of GPU memory" lines all sat under a
# green record. The tally reads the GM run's
# console.txt, gives each such line to its scene, and makes the cell amber.
# Two Pi 4 GM run directories are built in a scratch directory from the
# fixtures, with the round-3 record (183, 33/0/0, pass): the Pi 4
# out-of-memory console as the earlier run, the terrain console as the new
# one. The row and the --prev diff must name the scenes; the exit stays 0
# (amber is a cell, the verdict is done).
echo
echo "== common-tally.py: the GM row per scene, and its --prev diff (testdata/glmark2-*)"
gmtmp=$(mktemp -d)
gm_prev=$(gm_dir pi4-oom prev)
gm_now=$(gm_dir terrain-0x502 now)
gout=$(python3 "$HERE/common-tally.py" pi4 --row "GM=$gm_now" --prev-row "GM=$gm_prev" 2>&1)
grc=$?
rm -rf "$gmtmp"
for want in "GM glmark2 rc=0 verdict=done result=record:GLMARK2" \
            "glmark2 cell amber; scenes in the console 2, clean 1, with known-bad lines 1" \
            "scene [terrain] <default>: amber, 17 lines (gl-error 16, incomplete-texture 1)" \
            "scene [terrain] <default>: gl-error 0 -> 16, incomplete-texture 0 -> 1, tiled-copy 2 -> 0" \
            "scene [refract] <default>: out-of-memory 1 -> 0, tiled-copy 3 -> 0"; do
    case "$gout" in
        *"$want"*) ok   "GM row: reports \"$want\"" ;;
        *)         bad  "GM row: MISSING \"$want\"" ;;
    esac
done
if [ "$grc" -eq 0 ]; then
    ok "GM row: exit 0 (amber is the cell; the verdict is done)"
else
    bad "GM row: exit $grc, expected 0"
fi
}
check_gm_mem_remark() {
# The remark "no glmark2-mem lines" belongs to a console without any. The sample prints
# "glmark2-mem: entry N before setup|end: ..." (no scene name): that console gets no remark,
# the refract console (no glmark2-mem line at all) keeps it.
echo
echo "== common-tally.py: the no-glmark2-mem remark only on a console without the lines"
gmtmp=$(mktemp -d)
for fx in mem-nameless refract-refused; do
    d=$gmtmp/$fx/20261004-1520-GM-d0932b24
    mkdir -p "$d"
    printf 'board=pi4\nboot=tryboot\nname=glmark2\nprobe=0\nimage=zephyr.bin\nimage_sha256=d0932b243a844247\nimage_build=YAKOGL_SAMPLE_TREE=42bd90ff\nt_reboot=100\nt_back=417\nback=1\n' > "$d/meta.txt"
    { cat "$HERE/testdata/glmark2-$fx.txt"; echo "15:47:01 yk-record: 594b1201 fc3f00b7 2184003f 03200258"; } > "$d/console.txt"
done
mout=$(python3 "$HERE/common-tally.py" pi4 --row "GM=$gmtmp/mem-nameless/20261004-1520-GM-d0932b24" 2>&1)
rout=$(python3 "$HERE/common-tally.py" pi4 --row "GM=$gmtmp/refract-refused/20261004-1520-GM-d0932b24" 2>&1)
rm -rf "$gmtmp"
case "$mout" in
    *"scenes in the console 2, clean 1, with known-bad lines 1"*) ok "GM row, glmark2-mem lines without a scene name: both scenes read" ;;
    *) bad "GM row, glmark2-mem lines without a scene name: scenes not read" ;;
esac
case "$mout" in
    *"no glmark2-mem lines"*) bad "GM row: the remark \"no glmark2-mem lines\" on a console that has them" ;;
    *) ok "GM row: no \"no glmark2-mem lines\" remark on a console that has them" ;;
esac
case "$rout" in
    *"(no glmark2-mem lines: "*) ok "GM row: the remark stays on a console without glmark2-mem lines" ;;
    *) bad "GM row: the remark is MISSING on a console without glmark2-mem lines" ;;
esac
}
check_gm_speed() {
echo
# common-tally.py --gm-table and --gm-diff (ms per frame per scene)
#
# Speed is read per scene in ms per frame (1000 / FPS) from same-board glmark2
# runs. The table pins the ms column, the gl-call time and the "end waited"
# count on the existing clean console; the diff pins the delta in ms and %,
# the 5% mark, a scene with no FPS or in one run only, and both scores on the
# two synthetic runs testdata/glmark2-speed-{a,b}.txt.
echo "== common-tally.py --gm-table / --gm-diff (testdata/glmark2-speed-*)"
tout=$(python3 "$HERE/common-tally.py" --gm-table "$HERE/testdata/glmark2-clean.txt" 2>&1)
for want in "[terrain] <default>                                 6    166.67     9.12  61 of 61" \
            "[conditionals] fragment-steps=0:vertex-steps=0     58     17.24     0.61  581 of 581" \
            "score 183; 5 scenes, 5 with an FPS, 492.35 ms/frame summed (5 from FrameTime, 0 from 1000/FPS)"; do
    case "$tout" in
        *"$want"*) ok   "gm-table: reports \"$want\"" ;;
        *)         bad  "gm-table: MISSING \"$want\"" ;;
    esac
done
dout=$(python3 "$HERE/common-tally.py" --gm-diff "$HERE/testdata/glmark2-speed-a.txt" \
       "$HERE/testdata/glmark2-speed-b.txt" 2>&1)
for want in "[build] <default>          10.00      9.80     -0.20    -2.0%" \
            "[shadow] <default>         50.00     40.00    -10.00   -20.0%  *" \
            "[terrain] <default>       125.00    125.00     +0.00    +0.0%" \
            "[refract] <default>            -    100.00         -        -  no FPS" \
            "[jellyfish] <default>          -     25.00         -        -  only in B" \
            "scenes moved by more than 5%: 1 of 5 (marked *)" \
            "score A 150, B 160 (+6.7%)"; do
    case "$dout" in
        *"$want"*) ok   "gm-diff: reports \"$want\"" ;;
        *)         bad  "gm-diff: MISSING \"$want\"" ;;
    esac
done
if grep -qF '*' <<<"$(grep -F '[build] <default>' <<<"$dout")"; then
    bad "gm-diff: a 2% move was marked"
else
    ok "gm-diff: a 2% move is not marked"
fi
# The same on a console shaped like a real one (testdata/glmark2-speed-late-{a,b}.txt): upstream
# prints "<info>:" when a scene starts and " FPS: n FrameTime: x ms" when it ends, so the driver's
# own lines and GL errors land between and the result line carries no scene. Five scenes of that
# shape (use-vbo=false, gouraud, blinn-phong-inf, terrain, shadow) are in it;
# refract has FPS 3 and FrameTime 403.8, jellyfish an FPS and no FrameTime.
ldout=$(python3 "$HERE/common-tally.py" --gm-diff "$HERE/testdata/glmark2-speed-late-a.txt" \
        "$HERE/testdata/glmark2-speed-late-b.txt" 2>&1)
for want in "[build] use-vbo=false                   6.38      6.25     -0.13    -2.0%" \
            "[shading] shading=gouraud               4.41      4.00     -0.41    -9.3%  *" \
            "[shading] shading=blinn-phong-inf       4.58      4.58     +0.00    +0.0%" \
            "[terrain] <default>                   181.65    125.00    -56.65   -31.2%  *" \
            "[shadow] <default>                    175.74     50.00   -125.74   -71.5%  *" \
            "[refract] <default>                   403.80    200.00   -203.80   -50.5%  *" \
            "[jellyfish] <default>                  50.00     40.00    -10.00   -20.0%  * (A: 1000/FPS) (B: 1000/FPS)" \
            "[ideas] speed=duration                     -         -         -        -  no FPS" \
            "scenes moved by more than 5%: 5 of 9 (marked *)" \
            "ms/frame: A 7 from FrameTime, 1 from 1000/FPS; B 7 from FrameTime, 1 from 1000/FPS"; do
    case "$ldout" in
        *"$want"*) ok   "gm-diff late FPS: reports \"$want\"" ;;
        *)         bad  "gm-diff late FPS: MISSING \"$want\"" ;;
    esac
done
ltout=$(python3 "$HERE/common-tally.py" --gm-table "$HERE/testdata/glmark2-speed-late-a.txt" 2>&1)
for want in "[refract] <default>                    3    403.80   390.00  30 of 30    FrameTime" \
            "[jellyfish] <default>                 20     50.00        -  -           1000/FPS" \
            "score 150; 9 scenes, 8 with an FPS, 830.19 ms/frame summed (7 from FrameTime, 1 from 1000/FPS)"; do
    case "$ltout" in
        *"$want"*) ok   "gm-table late FPS: reports \"$want\"" ;;
        *)         bad  "gm-table late FPS: MISSING \"$want\"" ;;
    esac
done
python3 "$HERE/common-tally.py" --gm-table "$HERE/testdata/README.md" >/dev/null 2>&1
if [ $? -eq 2 ]; then
    ok "gm-table: a file without scene lines is a usage error (exit 2)"
else
    bad "gm-table: a file without scene lines did not exit 2"
fi
}
check_gm_rare_shapes() {
# Rare shapes of the console: a header with driver text glued to it and no glmark2-mem /
# glmark2-frame line (the options are read in full, up to the first text that is no option); one
# scene run twice before its frame line arrives (each frame line goes to its own run); a run that
# set up failed before the run with an FPS (a failed run prints no frame line, so the line goes
# to the run with an FPS).
echo
echo "== common-tally.py --gm-table: a glued header, a scene run twice, a failed run first"
b2_cases=(glued-header:"[build] use-vbo=false:interleave=true    157      6.38"
          glued-header:"[shading] shading=gouraud                227      4.41"
          twice-before-frame:"[build] use-vbo=false       157      6.38     2.73  1 of 1568"
          twice-before-frame:"[build] use-vbo=false #2    100     10.00     9.00  7 of 1000"
          failed-then-fps:"[build] use-vbo=false #2    157      6.38     2.73  1 of 1568")
for case in "${b2_cases[@]}"; do
    f=${case%%:*}; want=${case#*:}
    gout=$(python3 "$HERE/common-tally.py" --gm-table "$HERE/testdata/glmark2-$f.txt" 2>&1)
    case "$gout" in
        *"$want"*) ok  "gm-table $f: reports \"$want\"" ;;
        *)         bad "gm-table $f: MISSING \"$want\"" ;;
    esac
done
}
check_gm_pictures() {
echo
# common-tally.py judges the glmark2 pictures (testdata/glmark2-picture-*)
#
# The "glmark2-picture:" lines are compared per scene with a committed reference
# table (glmark2-pictures.txt, a column per board). The fixtures are judged
# against testdata/glmark2-pictures-test.txt (a pi4 column of three scenes):
# match (a probe 3 levels off, crc16 differs: still a match), mismatch
# (terrain's centre probe and mean), all-black (shadow) and absent (terrain's
# readback failed), through a Pi 4 GM run directory (the cell) and
# --gm-pictures; a board with no column (am62p) has no reference. The
# production table must have its host column of the 33 default scenes.
echo
echo "== common-tally.py: the glmark2 pictures against the reference table (testdata/glmark2-picture-*)"
pictab="$HERE/testdata/glmark2-pictures-test.txt"
pictmp=$(mktemp -d)
pic_expect match "$(pic_row match)" \
    "glmark2 cell green; scenes in the console 3" \
    "glmark2 pictures against column pi4: 3 scenes, match 3" \
    "scene [terrain] <default>: picture match (crc16 4321, reference 1234)"
pic_expect mismatch "$(pic_row mismatch)" \
    "glmark2 cell amber; scenes in the console 3" \
    "glmark2 pictures against column pi4: 3 scenes, match 2, mismatch 1" \
    "scene [terrain] <default>: picture mismatch (probe c 7a2020 vs 7a9ec0 (off 160); mean 90 60 50 vs 90 120 100 (off 60))"
pic_expect all-black "$(pic_row black)" \
    "glmark2 cell failed; scenes in the console 3" \
    "glmark2 pictures against column pi4: 3 scenes, match 2, black 1" \
    "scene [shadow] <default>: picture black (all black, the reference is not)"
pic_expect absent "$(pic_row absent)" \
    "glmark2 cell amber; scenes in the console 3" \
    "scene [terrain] <default>: picture absent (the readback failed)"
# a value that does not parse (one extra character) is unreadable with its raw text; only a literal
# "absent ..." line is absent
pic_expect unreadable "$(pic_row unreadable)" \
    "glmark2 cell amber; scenes in the console 3" \
    "glmark2 pictures against column pi4: 3 scenes, match 1, absent 1, unreadable 1" \
    "scene [terrain] <default>: picture unreadable (does not parse: 800x600; probes c 7a9ec0ff, tl 5f8fd0ff," \
    "scene [shadow] <default>: picture absent (the readback failed)"
# a mismatch is the cell; the verdict stays done, so the row exits 0 (--gm-pictures exits 1)
COMMON_TALLY_PICTURES="$pictab" python3 "$HERE/common-tally.py" pi4 --row "GM=$(pic_dir mismatch)" >/dev/null 2>&1
if [ $? -eq 0 ]; then
    ok "pictures mismatch: the row exits 0 (amber is the cell; the verdict is done)"
else
    bad "pictures mismatch: the row did not exit 0"
fi
python3 "$HERE/common-tally.py" --gm-pictures "$HERE/testdata/glmark2-picture-match.txt" pi4 --table "$pictab" >/dev/null 2>&1
mrc=$?
python3 "$HERE/common-tally.py" --gm-pictures "$HERE/testdata/glmark2-picture-mismatch.txt" pi4 --table "$pictab" >/dev/null 2>&1
xrc=$?
if [ "$mrc" -eq 0 ] && [ "$xrc" -eq 1 ]; then
    ok "--gm-pictures: exit 0 on a match, 1 on a mismatch"
else
    bad "--gm-pictures: exit $mrc on a match (want 0), $xrc on a mismatch (want 1)"
fi
nref=$(python3 "$HERE/common-tally.py" --gm-pictures "$HERE/testdata/glmark2-picture-match.txt" am62p --table "$pictab" 2>&1)
pic_expect no-reference "$nref" \
    "glmark2 pictures against column am62p: 3 scenes, match 0, no-reference 3" \
    "scene [jellyfish] <default>: picture no reference"
rm -rf "$pictmp"
# --gm-picture-lines prints a console as table lines, with the console's own text
plines=$(python3 "$HERE/common-tally.py" --gm-picture-lines "$HERE/testdata/glmark2-picture-match.txt" pi4 2>/dev/null | grep -c '^pi4 | \[')
if [ "$plines" -eq 3 ]; then
    ok "--gm-picture-lines: 3 table lines for the pi4 column"
else
    bad "--gm-picture-lines: $plines line(s), want 3"
fi
hostn=$(grep -c '^host | ' "$HERE/glmark2-pictures.txt")
if [ "$hostn" -eq 33 ]; then
    ok "glmark2-pictures.txt: a host column of 33 scenes (the parse is checked by --self-test)"
else
    bad "glmark2-pictures.txt: host column has $hostn line(s), want 33"
fi
}
check_gm_pages() {
# common-tally.py reads glmark2-pages.txt on the i.MX8MP (testdata/imx8mp-pages)
#
# The i.MX8MP has no console: `tools/board.sh imx8mp gm-lines <outdir>` decodes the page records
# into <outdir>/glmark2-pages.txt (driver/docs/glmark2.md, "Per scene without a console").
# testdata/imx8mp-pages/glmark2-pages.txt is that decoder's output on the 18 synthetic page runs of
# driver/rust/tests/gm-record/runs (tools/board_selftest.sh and the record tests pin it); the
# GM run directory beside it is a synthetic record. Checked: the GM row's speed and picture
# verdicts, what the record drops shown as "not in record" (no failure), and the table, diff
# and picture modes taking the file.
echo
echo "== common-tally.py: the i.MX8MP GM row from glmark2-pages.txt (testdata/imx8mp-pages)"
pg="$HERE/testdata/imx8mp-pages"
pgout=$(python3 "$HERE/common-tally.py" imx8mp "$pg" 2>&1)
pg_expect row "$pgout" \
    "glmark2 cell amber; scenes in glmark2-pages.txt 30, with an FPS 28, 515.67 ms/frame summed" \
    "not in record: FrameTime, the gl / swap / show / frame means, the glmark2-mem lines, the GL error lines" \
    "glmark2 pictures against column imx8mp: 4 scenes, match 0, mismatch 2, absent 1, not-in-record 1" \
    "scene [terrain] <default>: picture mismatch (probe c 6080a0 vs " \
    "scene [jellyfish] <default>: picture absent (the readback failed)" \
    "scene [conditionals] fragment-steps=0:vertex-steps=0: picture not in record (page P0 of scene 25 missing)"
# a missing page is no failure: the row stays verdict done and exits 0 (a mismatch is only the cell)
case "$pgout" in
    *"rows 1, with a run 1, without 0; verdict done 1, other 0"*) ok "pages row: verdict done" ;;
    *) bad "pages row: verdict done 1 missing" ;;
esac
pgtab=$(python3 "$HERE/common-tally.py" --gm-table "$pg/glmark2-pages.txt" 2>&1)
pg_expect table "$pgtab" \
    "[terrain] <default>" \
    "score not in record; 30 scenes, 28 with an FPS, 515.67 ms/frame summed (0 from FrameTime, 28 from 1000/FPS)" \
    "not in record  not in record 1000/FPS" \
    "FrameTime, the gl / swap / show / frame means and the GL error lines are not in record"
case "$pgtab" in
    *"[terrain] <default>"*" 6 "*"166.67 not in record"*) ok "pages table: terrain 6 FPS, 166.67 ms/frame" ;;
    *) bad "pages table: terrain row not 6 FPS, 166.67 ms/frame" ;;
esac
pgdiff=$(python3 "$HERE/common-tally.py" --gm-diff "$pg/glmark2-pages.txt" "$pg/glmark2-pages.txt" 2>&1)
pg_expect diff "$pgdiff" \
    "scenes moved by more than 5%: 0 of 30" \
    "ms/frame: A 0 from FrameTime, 28 from 1000/FPS; B 0 from FrameTime, 28 from 1000/FPS" \
    "score A not in record, B not in record"
pgpic=$(python3 "$HERE/common-tally.py" --gm-pictures "$pg/glmark2-pages.txt" imx8mp 2>&1)
pg_expect pictures "$pgpic" \
    "glmark2 pictures against column imx8mp: 4 scenes, match 0, mismatch 2, absent 1, not-in-record 1"
# the same file in a run directory is found there; a console beats it (no console in the fixture)
pgrun=$(mktemp -d)
mkdir "$pgrun/GM-run"
cp "$pg"/20261018-0000-GM-aaaaaaaa/*.txt "$pgrun/GM-run/"
cp "$pg/glmark2-pages.txt" "$pgrun/GM-run/"
pgrow=$(python3 "$HERE/common-tally.py" imx8mp --row "GM=$pgrun/GM-run" 2>&1)
pg_expect run-dir "$pgrow" "glmark2 cell amber; scenes in glmark2-pages.txt 30"
rm "$pgrun/GM-run/glmark2-pages.txt"
pgnone=$(python3 "$HERE/common-tally.py" imx8mp --row "GM=$pgrun/GM-run" 2>&1)
pg_expect without "$pgnone" "glmark2 cell green (record only); per-scene lines absent (no console)"
rm -rf "$pgrun"
}
check_glmark2_ms() {
echo "== glmark2-ms.py (testdata/glmark2-ms)"
GMS=$HERE/glmark2-ms.py
GMD=$HERE/testdata/glmark2-ms
for b in pi4 imx8mp am62p split; do
    out=$(python3 -I "$GMS" "$GMD/pass-$b.txt" 2>&1)
    rc=$?
    if [ "$rc" -eq 0 ] && [ "$out" = "$(cat "$GMD/pass-$b.expected")" ]; then
        ok "$b: table as expected, exit 0"
    else
        bad "$b: exit $rc (want 0) or the table differs from pass-$b.expected"
        printf '%s\n' "$out" | sed 's/^/        | /'
    fi
    out=$(python3 -I "$GMS" --cells "$GMD/pass-$b.txt" 2>&1)
    rc=$?
    if [ "$rc" -eq 0 ] && [ "$out" = "$(cat "$GMD/pass-$b.cells")" ]; then
        ok "$b: --cells as expected, exit 0"
    else
        bad "$b: --cells exit $rc (want 0) or differs from pass-$b.cells"
        printf '%s\n' "$out" | sed 's/^/        | /'
    fi
done
gmscase "a cut-off FrameTime" fail-damaged.txt 1 'FAIL: damaged scene line'
gmscase "a started scene with no result" fail-missing.txt 1 'FAIL: scene started, no result line'
gmscase "no glmark2 output" fail-nooutput.txt 2 '^error: no glmark2 output'
}
check_mali_gles2_tree() {
# tools/cts/mali-gles2-tree.txt covers the whole GLES2 mustpass list: every
# one of its 17165 cases matched by exactly one row (check-gles3-tree.py exits
# 0 only then), --max 400 bounding the cases per image.
echo
echo "== mali-gles2-tree.txt covers gles2-mustpass.txt once"
if mt_out=$(python3 -I "$HERE/check-gles3-tree.py" --mustpass "$HERE/gles2-mustpass.txt" --max 400 "$HERE/mali-gles2-tree.txt" 2>&1) \
   && grep -q '17165 matched once, 0 not matched, 0 matched more than once' <<<"$mt_out"; then
    ok "mali-gles2-tree.txt: 17165 cases matched once"
else
    bad "mali-gles2-tree.txt coverage failed: $(printf '%s\n' "$mt_out" | tail -2 | paste -sd';' -)"
fi
}

# The checks are the check_<name> functions above.
checks() { declare -F | sed -n 's/^declare -f check_//p'; }
case "${1-}" in
--list) checks; exit 0 ;;
--check)
    case " $(checks | tr '\n' ' ') " in *" ${2-} "*) ;; *) echo "cts-selftest.sh: no check '${2-}' (--list names them)" >&2; exit 2 ;; esac
    "check_$2" ;;
"") for c in $(checks); do "check_$c"; done ;;
*) echo "usage: tools/cts/cts-selftest.sh [--list | --check <name>]" >&2; exit 2 ;;
esac

if [ "$fail" -eq 0 ]; then
    echo "== all checks passed"
else
    echo "== $fail check(s) FAILED" >&2
fi
[ "$fail" -eq 0 ]
