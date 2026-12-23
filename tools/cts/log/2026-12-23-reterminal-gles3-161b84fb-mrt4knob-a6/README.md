<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-23-reterminal-gles3-161b84fb-mrt4knob-a6: Pi 4 dEQP-GLES3 mrt4knob-a6 at 161b84fb, measured on the reTerminal (CM4)

commit: 161b84fb9ddfe38cfe52635f14190572e74bf0bb

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-23-reterminal-pi4-gles3-161b84fb-mrt4knob-a6` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Measured on the reTerminal (CM4: Compute Module 4, BCM2711, V3D 4.2), not on the Raspberry Pi 4.
Images built with V3D_DEQP_MRT4=1 (CONFIG_V3D_DEQP_MRT4=y, v3d_debug_set_draw_targets(4)) from tools/cts/reterminal-mrt4-tree.txt; run with tools/board.sh reterminal tree, console copied from the serial console (BOARD_UART=file:).
