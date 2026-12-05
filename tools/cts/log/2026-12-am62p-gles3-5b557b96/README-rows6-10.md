<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 rows 6-10 at 5b557b96

commit: 5b557b96d4a8b681461d707b8c0e20655c41a794

Plan #400 item tip-r0b. Rows 6-10 (0-based; img7 to img11) of `tools/cts/am62p-gles3-tree.txt`
(table sha256 db3ff46b9f5e401edac2f9f206725c07d5a3ad38412428f679f3133d38d89f1e), built from
5b557b96d with `tools/cts/board-stage.sh am62p gles3`, run 2026-12-05 detached with
`TREE_ROWS=6-10 RUN_BOUND=900 RETURN_BOUND=240 BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`,
`BOARD_BOOT=uboot-mmc`. `YAKOGL_MSAA_FBO`, `DEQP_PVR_NATIVE_3D` and `DEQP_PVR_INSTANCE_DIVISOR`
unset (library defaults). Raw logs: gitignored `records/am62p/20261205-1328-gles3-rows6-10-5b557b96/`
(redacted with `tools/cts/console-redact.py`). No re-split was needed: every image ended `done`
inside the 600 s watchdog with 0 resets.

| row | image | image sha256 (first 16) | cases | Pass | Fail | NotSupported | QualityWarning | NoResult | verdict | resets | board seconds |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 6 | img7 | 5c970a889747f5af | 333 | 333 | 0 | 0 | 0 | 0 | done | 0 | 461 |
| 7 | img8 | a236adc369f68b8d | 304 | 256 | 48 | 0 | 0 | 0 | done | 0 | 399 |
| 8 | img9 | 0110114092d72cf3 | 332 | 284 | 48 | 0 | 0 | 0 | done | 0 | 483 |
| 9 | img10 | c48eaddd1a0c75e4 | 671 | 623 | 48 | 0 | 0 | 0 | done | 0 | 221 |
| 10 | img11 | de3d82118e76d739 | 1846 | 1835 | 11 | 0 | 0 | 0 | done | 0 | 153 |
| total | | | 3486 | 3331 | 155 | 0 | 0 | 0 | | 0 | |

"board seconds" is `back_after` of the board.sh verdict line (the time until the board was back,
against the 600 s watchdog). Every mustpass case of rows 6-10 (3486) has a result; there is no NoResult.

board.sh verdict lines:

```
row 6: board.sh am62p img7-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=461s
row 7: board.sh am62p img8-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=399s
row 8: board.sh am62p img9-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=483s
row 9: board.sh am62p img10-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=221s
row 10: board.sh am62p img11-5b557b96 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=153s
```

The 155 Fail cases (`notpass-rows6-10.tsv`):

- `builtin_functions.precision.matrixcompmult`, `outerproduct`, `transpose`: 48 each (144;
  "Shader output 0 is outside acceptable range", the matrix precision defect).
- `shaders.fragdepth`: 11 (compare.dynamic, dynamic_conditional_write, fragcoord_z,
  uniform_conditional_write, uniform_loop_write, write_in_function; write.dynamic,
  dynamic_conditional_write, uniform_conditional_write, uniform_loop_write, write_in_function).

`builtin_functions.common.modf` is in another row and not part of this slice. The console's
case lines were read by a one-off parser into the TSV through `tools/cts/gles3-notpass.py`
(`--commit 5b557b96`, the mustpass list), filtered to the mustpass cases of rows 6-10.
