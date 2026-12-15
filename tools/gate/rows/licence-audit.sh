#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The licence audit (tools/license_audit.py): an SPDX header or an
# allowlist row for every tracked file. It reads every tracked file, so
# every change reaches it. The classes it fails on, undecided among them, are the
# audit's own default (GATE_CLASSES in tools/license_audit.py, which its
# --self-test checks).
# gate-row: row: tools   licence audit (SPDX header or allowlist row for every tracked file)
# gate-row: run: tools/gate/rows/licence-audit.sh
set -u
exec python3 -I tools/license_audit.py
