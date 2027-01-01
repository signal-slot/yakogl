<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-01-reterminal-gles3-b3b7ccda-rows39-51: Pi 4 dEQP-GLES3 rows39-51 at b3b7ccda, measured on the reTerminal (CM4)

commit: b3b7ccda65fc24f775256184b8f3fe09472e3d90

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2027-01-01-reterminal-pi4-gles3-b3b7ccda-rows39-51` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2027-01-01-reterminal-pi4-gles3-b3b7ccda-rows39-51`: rows 40-52 of `tools/cts/pi4-gles3-tree.txt` (13 images: S03a7b S04 S05 S06 S07 S08 S09 S10 S11 S12 S13 S14 S15).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.
Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 40 | S03a7b | 102 | 0 | 0 | 0 | - | 0 | 0 | DONE, all passed |
| 41 | S04 | 1 | 0 | 0 | 0 | - | 0 | 0 | DONE, all passed |
| 42 | S05 | 1 | 0 | 0 | 0 | - | 0 | 0 | DONE, all passed |
| 43 | S06 | 1 | 0 | 0 | 0 | - | 0 | 0 | DONE, all passed |
| 44 | S07 | 1 | 0 | 0 | 0 | - | 0 | 0 | DONE, all passed |
| 45 | S08 | 1 | 0 | 0 | 0 | - | 0 | 0 | DONE, all passed |
| 46 | S09 | 1156 | 0 | 0 | 0 | - | 0 | 0 | DONE, all passed |
| 47 | S10 | 690 | 0 | 0 | 0 | - | 0 | 0 | DONE, all passed |
| 48 | S11 | 756 | 0 | 0 | 0 | - | 0 | 0 | DONE, all passed |
| 49 | S12 | 1216 | 0 | 0 | 0 | - | 0 | 0 | DONE, all passed |
| 50 | S13 | 957 | 0 | 0 | 0 | - | 0 | 0 | DONE, all passed |
| 51 | S14 | 594 | 0 | 0 | 0 | - | 0 | 0 | DONE, all passed |
| 52 | S15 | 972 | 0 | 0 | 0 | - | 0 | 0 | DONE, all passed |

Plan #638, item `g3-39` (issue #339): rows 39-51 of `tools/cts/pi4-gles3-tree.txt`, counted from 0 as `TREE_ROWS` counts them (the table above counts from 1), of the dEQP-GLES3 run from one commit. An end line counts every case the image ran, also those outside the mustpass; the table counts the mustpass cases only.

Fail: none. Incomplete images: none. Mustpass cases of these rows without a result: none. Images run more than once: none. GPU recoveries and hangs: none.

## How it was built and run

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b` (VK-GL-CTS at 93bca01).
- Stage 2: `DEQP_MODULE=gles3 tools/cts/pi4-deqp-images.sh tools/cts/pi4-gles3-tree.txt <img-dir> S03a7b S04 S05 S06 S07 S08 S09 S10 S11 S12 S13 S14 S15` from a clean detached worktree of the commit; every image `rc=0 build=b3b7ccda6`.
- Run: `TREE_ROWS=39-51 RUN_BOUND=900 tools/board.sh reterminal tree`, `BOARD_MUSTPASS` the gles3 list, the console read through the farm's serial bridge. One tryboot per image, back to Linux by the PM watchdog. No separate watchdog image was run first.
- The consoles: carriage returns and NUL bytes removed, the root PARTUUID replaced by `<partuuid>`, then `tools/cts/console-redact.py`.

## Images

| image | sha256 |
|---|---|
| S03a7b | `ef5a0d4a448d72deaa943ef8e4ea6fdca8c99e2c22396bc00c5f24801a09f041` |
| S04 | `c0136f06759dbc45de5a6a8b98146857fcedadbfa5ebbccd592121f632d34590` |
| S05 | `8f75eab80010e6dcdb52192f703bc7a616a5c42aaa9751a4115ad853bf7d50e8` |
| S06 | `41826a3f31fea4b36075f4db2021c369986c4a42def6bfe73167a2f9df495eb7` |
| S07 | `474e1eaa4ce46f544b2ee3886e4faca2b1cc9dc0117f0a87a5ab2e37769855bb` |
| S08 | `f3a6e8e81be9c36252417212d8f1c8d429a9d6e758a6ab8ffab892e1cab02669` |
| S09 | `78014878041fabe05b9857a1d17885b51864b9ffaf1a7e7c837cd3365098b553` |
| S10 | `3ba2687e50f434eeddf71ff58d1b8640298ed2908aba82e9161f603c6c8aec8a` |
| S11 | `c8d2536eb5aa573f2b6718b2616e12b0d1f82e7722ccaafc88a558f285fe9ce9` |
| S12 | `f6e72192df9f132cfa11269acbea0a29591f7a2a1a04f7d1fb70835adc2f6299` |
| S13 | `e447281cbd97d0e7862beb6c6a8b7348c28f62aa1906e9f8b045328c1078f45b` |
| S14 | `563a3db7810a5e74051c2ec7801ae7b882a1e12b2a416b961c99cef7fb1bb579` |
| S15 | `1ec18456737a8614d772e90156cb73ce4c78645f07bf3615dde8739f53da745e` |

## Verdict lines (as `tools/board.sh` printed them)

```
board.sh reterminal S03a7b rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal S04 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal S05 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal S06 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=347s measured_on=reTerminal(CM4)
board.sh reterminal S07 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=352s measured_on=reTerminal(CM4)
board.sh reterminal S08 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal S09 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=343s measured_on=reTerminal(CM4)
board.sh reterminal S10 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=350s measured_on=reTerminal(CM4)
board.sh reterminal S11 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal S12 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal S13 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal S14 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal S15 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
```

Each image's end line:

```
S03a7b: v3d_deqp: build b3b7ccda6 DONE, all passed: 102 cases, P 102 F 0 R 0 N 0 other 0
S04: v3d_deqp: build b3b7ccda6 DONE, all passed: 1 cases, P 1 F 0 R 0 N 0 other 0
S05: v3d_deqp: build b3b7ccda6 DONE, all passed: 1 cases, P 1 F 0 R 0 N 0 other 0
S06: v3d_deqp: build b3b7ccda6 DONE, all passed: 1 cases, P 1 F 0 R 0 N 0 other 0
S07: v3d_deqp: build b3b7ccda6 DONE, all passed: 4 cases, P 4 F 0 R 0 N 0 other 0
S08: v3d_deqp: build b3b7ccda6 DONE, all passed: 1 cases, P 1 F 0 R 0 N 0 other 0
S09: v3d_deqp: build b3b7ccda6 DONE, all passed: 1156 cases, P 1156 F 0 R 0 N 0 other 0
S10: v3d_deqp: build b3b7ccda6 DONE, all passed: 1032 cases, P 1032 F 0 R 0 N 0 other 0
S11: v3d_deqp: build b3b7ccda6 DONE, all passed: 756 cases, P 756 F 0 R 0 N 0 other 0
S12: v3d_deqp: build b3b7ccda6 DONE, all passed: 1295 cases, P 1295 F 0 R 0 N 0 other 0
S13: v3d_deqp: build b3b7ccda6 DONE, all passed: 957 cases, P 957 F 0 R 0 N 0 other 0
S14: v3d_deqp: build b3b7ccda6 DONE, all passed: 594 cases, P 594 F 0 R 0 N 0 other 0
S15: v3d_deqp: build b3b7ccda6 DONE, all passed: 972 cases, P 972 F 0 R 0 N 0 other 0
```
