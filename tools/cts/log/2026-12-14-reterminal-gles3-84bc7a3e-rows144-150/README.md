<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-14-reterminal-gles3-84bc7a3e-rows144-150: Pi 4 dEQP-GLES3 rows144-150 at 84bc7a3e, measured on the reTerminal (CM4)

commit: 84bc7a3e33bc175fb62c9ff7be87c909bbdff620

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-14-reterminal-pi4-gles3-84bc7a3e-rows144-150` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

Session `2026-12-14-reterminal-pi4-gles3-84bc7a3e-rows144-150`: rows 145-151 of `tools/cts/pi4-gles3-tree.txt` (7 images: UB2 UB3 UA1 UA2 UA3 VA1 VA2).
Per-image files, relative to this directory: `<LABEL>.console.txt`, `<LABEL>.tally.txt`. Counts are the mustpass view of the tally's TOTAL line; '-' is unknown.
Measured on the reTerminal (CM4), BCM2711 / V3D 4.2, not on the Raspberry Pi 4.

| row | image | Pass | Fail | NotSupported | other | run | GPU recoveries | hangs | verdict |
|---|---|---|---|---|---|---|---|---|---|
| 145 | UB2 | 754 | 1 | 0 | 0 | - | - | - | DONE |
| 146 | UB3 | 631 | 0 | 0 | 0 | - | - | - | incomplete (no complete deqp summary) |
| 147 | UA1 | 760 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 148 | UA2 | 1014 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 149 | UA3 | 408 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 150 | VA1 | 203 | 0 | 0 | 0 | - | - | - | DONE, all passed |
| 151 | VA2 | 802 | 0 | 0 | 0 | - | - | - | DONE, all passed |

UB3 ran past the image's record deadline: the record came at 210 s after boot with 621 cases, all Pass (`v3d_deqp: build 84bc7a3e3 INCOMPLETE (the photo deadline came first)`). dEQP went on and printed 10 more `deqp: Pass` lines before the watchdog reset; the tally above counts them (631), `cases.tsv` does not (it reads the 621 cases of the image's own counters), so 11 of the row's 632 mustpass cases have no result in `cases.tsv` (the last of `ubo.single_struct_array`). No job hung, no MMU fault, no GPU recovery; the cases are slow on the board (slowest 2531 ms): the cause is time, not an abort.
UB2 was run twice from the same image. The console of the first run was spoiled on the host (the session agent's relay into the console file wrote one stretch twice) and is not used; it read the same 757 results (756 Pass, 1 Fail: dEQP-GLES3.functional.ubo.random.nested_structs_instance_arrays.16). The second run's console is the one in this directory.
