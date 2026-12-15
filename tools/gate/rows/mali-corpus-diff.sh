#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The corpus differential's tool (tools/mali/corpus_diff.py) checked
# without Mesa or the CTS: the pairing of single shaders and their
# partners, the dEQP and glmark2 inputs, the verdicts and the summary, and
# the tool as a command on four committed programs (it runs the Rust test
# on them). Our side, tests/mali_corpus_diff.rs, has its row in its own
# header. The row passes when the unittest run ends in OK.
# gate-row: row: run     mali corpus_diff self-test (four committed programs, no Mesa)
# gate-row: run: tools/gate/rows/mali-corpus-diff.sh
# gate-row: scope: mali local
# gate-row: reads: **/Cargo.toml .gitignore Cargo.lock build.rs driver/.gitignore driver/rust/**
# gate-row:   examples/triangle/** src/** tests/* tests/mali_ref/* tools/check_rustc_slot.py
# gate-row:   tools/mali/* tools/mali/*/fstex_cubeno_texcoord_rawtenth.expect.json
# gate-row:   tools/mali/*/fstex_cubeno_texcoord_rawtenth.frag
# gate-row:   tools/mali/*/fstex_cubeno_texcoord_rawtenth.vert tools/mali/*/tri.expect.json
# gate-row:   tools/mali/*/tri_varying.expect.json tools/mali/*/tri_varying.frag
# gate-row:   tools/mali/*/tri_varying.vert
set -u
out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_corpus_diff.py 2>&1) ||
  { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -4
grep -q '^OK' <<<"$out" || { echo "corpus_diff: unittest did not end in OK"; exit 1; }
