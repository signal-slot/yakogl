#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The licence audit (tools/license_audit.py): an SPDX header or an
# allowlist row for every tracked file. Its scope is `licence`, which every
# change reaches, so a diff that reaches no `tools` path (a data file under
# tools/v3d) still meets it: every added or changed file is a tracked file
# the audit reads. The classes it fails on, undecided among them, are the
# audit's own default (GATE_CLASSES in tools/license_audit.py, which its
# --self-test checks).
# gate-row: row: tools   licence audit (SPDX header or allowlist row for every tracked file)
# gate-row: run: tools/gate/rows/licence-audit.sh
# gate-row: scope: licence
# gate-row: reads: **
set -u
exec python3 -I tools/license_audit.py
