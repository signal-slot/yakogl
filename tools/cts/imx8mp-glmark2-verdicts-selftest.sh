#!/bin/bash
# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/cts/imx8mp-glmark2-verdicts.py lints the verdict table of the by-eye
# note (docs/notes/imx8mp-glmark2-pictures-by-eye.md): 33 scenes, record path,
# commit, verdict word, dump-versus-photograph shape; this runs the checker
# on tools/cts/testdata/imx8mp-glmark2-verdicts/. Host only.
# gate-row: row: tools   imx8mp-glmark2-verdicts-selftest.sh (the i.MX8MP glmark2 by-eye verdict table lint)
# gate-row: run: no_board_env bash tools/cts/imx8mp-glmark2-verdicts-selftest.sh
# gate-row: reads: tools/cts/imx8mp-glmark2-verdicts.py
# gate-row:   tools/cts/testdata/imx8mp-glmark2-verdicts/**
#
#   tools/cts/imx8mp-glmark2-verdicts-selftest.sh
#
# Host-only: the checks of tools/cts/imx8mp-glmark2-verdicts.py on the
# fixtures in tools/cts/testdata/imx8mp-glmark2-verdicts/.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
exec python3 -I "$HERE/imx8mp-glmark2-verdicts.py" --self-test
