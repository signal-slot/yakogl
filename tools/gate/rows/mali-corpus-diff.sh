#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The corpus differential's tool (tools/mali/corpus_diff.py) checked
# without Mesa or the CTS: the pairing of single shaders and their
# partners, the dEQP and glmark2 inputs, the verdicts and the summary, and
# the tool as a command on four committed programs (it runs the Rust test
# on them). Our side, tests/mali_corpus_diff.rs, has its row in its own
# header. The row requires the 9 planned tests.
# gate-row: row: run     mali corpus_diff self-test (four committed programs, no Mesa)
# gate-row: run: tools/gate/rows/mali-corpus-diff.sh
# gate-row: scope: mali local
set -u
out=$(PYTHONDONTWRITEBYTECODE=1 python3 -I tools/mali/test_corpus_diff.py 2>&1) ||
  { printf '%s\n' "$out" | tail -30; exit 1; }
printf '%s\n' "$out" | tail -4
printf '%s\n' "$out" | grep -q '^Ran 9 tests in ' || { echo "corpus_diff: not the 9 planned tests"; exit 1; }
