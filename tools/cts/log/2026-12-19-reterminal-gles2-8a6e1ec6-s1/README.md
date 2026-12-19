<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-19-reterminal-gles2-8a6e1ec6-s1: Pi 4 dEQP-GLES2 s1 at 8a6e1ec6, measured on the reTerminal (CM4)

commit: 8a6e1ec6a025d7904883b7063ca9022499d16cce

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-19-reterminal-pi4-gles2-8a6e1ec6-s1` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2026-12-19-reterminal-pi4-gles2-8a6e1ec6-s1`: rows 13-13 of `tools/cts/pi4-full-tree.txt` (1 images: S1).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 13 | S1 | 2949 | 0 | 0 | 0 | - | - | - | complete |

Plan #535 item reterminal-s1-verify: only image S1 of tools/cts/pi4-full-tree.txt (row 13, TREE_ROWS=12), built with tools/cts/pi4-deqp-images.sh from origin/main 8a6e1ec6a, which holds the photo-deadline fix (276419551, the landed form of bd5aacdfa), run with tools/board.sh reterminal tree on the reTerminal (CM4), not on the Raspberry Pi 4.
Verdict line: board.sh reterminal S1 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:deqp_summary resets=0 record=absent back_after=341s measured_on=reTerminal(CM4)
The image printed: deqp: summary: 2949 cases begun, 2949 with a result, 0 without. Every S1 case has its v3d_deqp case line, the unary_operator.pre_increment_result and pre_increment_effect cases included.
Run with RETERMINAL_END_RE='^deqp: summary: ': with the reTerminal's default end line the capture stopped 5 s after the image's INCOMPLETE record line (the photo deadline, 210 s after boot), before dEQP finished S1. A first run of this session with the default end line left 19 pre_increment_result cases with no case line in its record (that run is not this slice).
