<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-reterminal-gles3-635737c2-ub2: Pi 4 dEQP-GLES3 ub2 at 635737c2, measured on the reTerminal (CM4)

commit: 635737c2030a36ac05e436168366d14830896060

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2027-01-01-reterminal-pi4-gles3-635737c2-ub2` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4:
BCM2711, V3D 4.2), not on the Raspberry Pi 4.**

Plan #638, item `a1-board-2` (issue #339): image UB2 of
`tools/cts/pi4-gles3-tree.txt` from current main, to see whether
`dEQP-GLES3.functional.ubo.random.nested_structs_instance_arrays.16` still
fails. Its result here is **Pass**:

```
deqp: Pass dEQP-GLES3.functional.ubo.random.nested_structs_instance_arrays.16
```

## What ran

Both images were built from a clean checkout at 635737c2030a (origin/main),
with no MSAA override (4x multisample is on by default for this image):

| image | built with | sha256 |
|---|---|---|
| GT | `tools/cts/common-images.sh --cases 66 reterminal tools/cts/common-tree.txt <dir> GT` (the watchdog image, run first) | `0684b2a8845d13155ff25382f9f8e75e4867d09df1ca34679ea0ad66d8a90f38` |
| UB2 | `DEQP_MODULE=gles3 tools/cts/pi4-deqp-images.sh tools/cts/pi4-gles3-tree.txt <dir> UB2` | `54d3ef1aef67f74f0713c40b820b9c110c22e7d513ccdfc1fad9c85a4f44eafc` |

Each ran once with `tools/board.sh reterminal run`, and the board came back to
Linux through the PM watchdog.

## Verdict lines (as `tools/board.sh` printed them)

```
board.sh reterminal GT rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_case resets=0 record=absent back_after=305s measured_on=reTerminal(CM4)
board.sh reterminal UB2 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=354s measured_on=reTerminal(CM4)
```

The image's end line:

```
v3d_deqp: build 635737c20 DONE, all passed: 757 cases, P 757 F 0 R 0 N 0 other 0
```
