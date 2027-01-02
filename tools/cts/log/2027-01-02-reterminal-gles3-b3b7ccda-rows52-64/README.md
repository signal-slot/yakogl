<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2027-01-02-reterminal-gles3-b3b7ccda-rows52-64: Pi 4 dEQP-GLES3 rows52-64 at b3b7ccda, measured on the reTerminal (CM4)

commit: b3b7ccda65fc24f775256184b8f3fe09472e3d90

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2027-01-02-reterminal-pi4-gles3-b3b7ccda-rows52-64` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2027-01-02-reterminal-pi4-gles3-b3b7ccda-rows52-64`: rows 53-65 of `tools/cts/pi4-gles3-tree.txt` (13 images: S16 S17 S18 S19 S20 S21 S22 S23 S24 S25 S26 S27 S5f).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.
Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 53 | S16 | 720 | 0 | 0 | 0 | 46.3 s | 0 | 0 | DONE, all passed |
| 54 | S17 | 716 | 0 | 0 | 0 | 44.8 s | 0 | 0 | DONE, all passed |
| 55 | S18 | 864 | 0 | 0 | 0 | 58.3 s | 0 | 0 | DONE, all passed |
| 56 | S19 | 716 | 0 | 0 | 0 | 49.5 s | 0 | 0 | DONE, all passed |
| 57 | S20 | 666 | 0 | 0 | 0 | 49.4 s | 0 | 0 | DONE, all passed |
| 58 | S21 | 680 | 0 | 0 | 0 | 42.8 s | 0 | 0 | DONE, all passed |
| 59 | S22 | 768 | 0 | 0 | 0 | 50.3 s | 0 | 0 | DONE, all passed |
| 60 | S23 | 866 | 0 | 0 | 0 | 50.4 s | 0 | 0 | DONE, all passed |
| 61 | S24 | 1126 | 0 | 0 | 0 | 76.6 s | 0 | 0 | DONE, all passed |
| 62 | S25 | 689 | 0 | 0 | 0 | 29.1 s | 0 | 0 | DONE, all passed |
| 63 | S26 | 700 | 0 | 0 | 0 | 31.8 s | 0 | 0 | DONE, all passed |
| 64 | S27 | 987 | 0 | 0 | 0 | 44.9 s | 0 | 0 | DONE, all passed |
| 65 | S5f | 66 | 0 | 0 | 0 | 7.9 s | 0 | 0 | DONE, all passed |

Plan #638, item `g3-52` (issue #339): rows 52-64 of `tools/cts/pi4-gles3-tree.txt`, counted from 0 as `TREE_ROWS` counts them (the table above counts from 1), of the dEQP-GLES3 run from one commit. An end line counts every case the image ran, also those outside the mustpass; the table counts the mustpass cases only.

Fail: none. Incomplete images: none. Mustpass cases of these rows without a result: none. Images run more than once: none. GPU recoveries and hangs: none.

## How it was built and run

- Stage 1: `tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b` (VK-GL-CTS at 93bca01).
- Stage 2: `DEQP_MODULE=gles3 tools/cts/pi4-deqp-images.sh tools/cts/pi4-gles3-tree.txt <img-dir> S16 S17 S18 S19 S20 S21 S22 S23 S24 S25 S26 S27 S5f` from a clean detached worktree of the commit; every image `rc=0 build=b3b7ccda6`. The builder was restarted between images after a time limit of the agent's shell; the image cut off then was rebuilt from nothing.
- Run: `TREE_ROWS=52-64 tools/board.sh reterminal tree`, `BOARD_MUSTPASS` the gles3 list, the console read through the farm's serial bridge. One tryboot per image, back to Linux by the PM watchdog. No separate watchdog image was run first.
- The consoles: carriage returns and NUL bytes removed, the root PARTUUID replaced by `<partuuid>`, then `tools/cts/console-redact.py`.

## Images

| image | sha256 |
|---|---|
| S16 | `719f56649c3c78a3a8c3558f22f79b9c73bff2ca7e7d519d91541164d31ea1cf` |
| S17 | `454be3bca6fa01df682dde9efbe85e0d54c5551dd2cec5945a91fe76f7e50ed9` |
| S18 | `a2f4d9689f625a945e42be24d7e94b7edbb6f02ca6c6f35b2803791470b43760` |
| S19 | `c383eaf80f6995548d08c95570d19b8a7e71713d8e8f7e125010cbaf178a486d` |
| S20 | `17d63880e9f1da61bf954bfe7ddfe82a3aa2d795f5b3a221685f220a0a29c08d` |
| S21 | `f508081a0676a3ab19a1544dc49b1c9c06fc8b045bbfcf163d91e1851c869fe0` |
| S22 | `69529b5902450fe2dfd518f96652d824e939446d7b0bba229af015b47276a69d` |
| S23 | `ec998ba5180160b441d9fc162337def70e91e5100047f6d6019334853150245b` |
| S24 | `26dc9bb7ffb52b60ef32bcc2a3f0f0510ffc5598ed0eb5c8913f6d03af7903e4` |
| S25 | `f2ede80c47f5b91f54d046658aebf9e800b3dd287fc88df09a57ab344f19fde6` |
| S26 | `bc16cc996ca3d0edc512e0dc4e0e4a09d9aee351d113e293368a64bf42ba4197` |
| S27 | `06ac02dfb80e3455ed90e977c01d563780b88a5378e0fb12999ad6be50b33ce9` |
| S5f | `162e4df1767b30d90db40902a8d0359d42e4633c83d47deb00389490e14a28f3` |

## Verdict lines (as `tools/board.sh` printed them)

```
board.sh reterminal S16 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=353s measured_on=reTerminal(CM4)
board.sh reterminal S17 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=350s measured_on=reTerminal(CM4)
board.sh reterminal S18 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=350s measured_on=reTerminal(CM4)
board.sh reterminal S19 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=339s measured_on=reTerminal(CM4)
board.sh reterminal S20 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=353s measured_on=reTerminal(CM4)
board.sh reterminal S21 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal S22 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=355s measured_on=reTerminal(CM4)
board.sh reterminal S23 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=355s measured_on=reTerminal(CM4)
board.sh reterminal S24 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=346s measured_on=reTerminal(CM4)
board.sh reterminal S25 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=355s measured_on=reTerminal(CM4)
board.sh reterminal S26 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal S27 rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=351s measured_on=reTerminal(CM4)
board.sh reterminal S5f rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=354s measured_on=reTerminal(CM4)
```

Each image's end line:

```
S16: v3d_deqp: build b3b7ccda6 DONE, all passed: 720 cases, P 720 F 0 R 0 N 0 other 0
S17: v3d_deqp: build b3b7ccda6 DONE, all passed: 720 cases, P 720 F 0 R 0 N 0 other 0
S18: v3d_deqp: build b3b7ccda6 DONE, all passed: 864 cases, P 864 F 0 R 0 N 0 other 0
S19: v3d_deqp: build b3b7ccda6 DONE, all passed: 716 cases, P 716 F 0 R 0 N 0 other 0
S20: v3d_deqp: build b3b7ccda6 DONE, all passed: 666 cases, P 666 F 0 R 0 N 0 other 0
S21: v3d_deqp: build b3b7ccda6 DONE, all passed: 680 cases, P 680 F 0 R 0 N 0 other 0
S22: v3d_deqp: build b3b7ccda6 DONE, all passed: 768 cases, P 768 F 0 R 0 N 0 other 0
S23: v3d_deqp: build b3b7ccda6 DONE, all passed: 866 cases, P 866 F 0 R 0 N 0 other 0
S24: v3d_deqp: build b3b7ccda6 DONE, all passed: 1198 cases, P 1198 F 0 R 0 N 0 other 0
S25: v3d_deqp: build b3b7ccda6 DONE, all passed: 699 cases, P 699 F 0 R 0 N 0 other 0
S26: v3d_deqp: build b3b7ccda6 DONE, all passed: 700 cases, P 700 F 0 R 0 N 0 other 0
S27: v3d_deqp: build b3b7ccda6 DONE, all passed: 1000 cases, P 1000 F 0 R 0 N 0 other 0
S5f: v3d_deqp: build b3b7ccda6 DONE, all passed: 100 cases, P 100 F 0 R 0 N 0 other 0
```
