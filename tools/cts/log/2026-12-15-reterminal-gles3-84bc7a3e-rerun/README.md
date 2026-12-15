<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# 2026-12-15-reterminal-gles3-84bc7a3e-rerun: Pi 4 dEQP-GLES3 rerun at 84bc7a3e, measured on the reTerminal (CM4)

commit: 84bc7a3e33bc175fb62c9ff7be87c909bbdff620

Measured on the reTerminal (CM4: Compute Module 4, BCM2711 / V3D 4.2, the Raspberry Pi 4's SoC and GPU), not on the Raspberry Pi 4.

The session `2026-12-15-reterminal-pi4-gles3-84bc7a3e-rerun` as a slice (tools/cts/pi4-slice.py): `cases.tsv` is read from the consoles by `tools/cts/slices.py cases`. The session README follows.

**Measured on the reTerminal (Seeed reTerminal, Raspberry Pi Compute Module 4:
BCM2711, V3D 4.2), not on the Raspberry Pi 4.** The CM4 has the Pi 4's SoC and
GPU and runs the Pi 4's `rpi_4b` images unchanged (`tools/board.sh reterminal`,
`docs/notes/reterminal-cm4.md`).


Plan #376 (reTerminal as a second V3D 4.2 runner), item `rt-g3-fix`: the
cases of the Pi 4 dEQP-GLES3 tree on the reTerminal whose newest result was
not at 84bc7a3e, rerun at 84bc7a3e so that the reTerminal's whole tree is one
commit. The list is what `tools/cts/slices.py state --board reterminal --set
gles3 --mustpass tools/cts/gles3-mustpass.txt --cases
Pass,Fail,NotSupported,QualityWarning,Unnamed` printed with a commit other than
84bc7a3e (2026-12-15):

- 11 cases with no result: the tail of `ubo.single_struct_array.*` from
  `per_block_buffer.std140_instance_array_fragment` on. The tree image UB3
  (slice `2026-12-14-reterminal-gles3-84bc7a3e-rows144-150`) reached its
  record deadline before them.
- 234 cases whose newest result came from the rerun slices at d23072f9
  (`-fboorder1` .. `-fboorder7`) and 44a4ad06 (`-fbods`): every case of those
  slices (their union is these 234; fbo.invalidate 131, fbo.msaa 70,
  fbo.render 33).

## What ran

Two images built with `tools/cts/pi4-deqp-images.sh` (`DEQP_MODULE=gles3`)
in a clean worktree at 84bc7a3e33bc, from a table outside the tree (one
`# image <LABEL>:` row per image, its filter the exact case names in mustpass
order); no file of the tree was changed. Stage 1:
`tools/cts/cts-build-zephyr.sh` with `MODULE=gles3`, `BOARD=rpi_4b`
(VK-GL-CTS at 93bca01). Only `CONFIG_DEQP_CASE` differs from the tree's
images; the PM watchdog is armed by the board layer.

| image | cases | sha256 | build |
|---|---|---|---|
| RUB | the 11 UB3 tail cases | `f10b0b8f44a77dbfa3d20de966fd58073bcb3c50bd368d0e79cc81511f541e1d` | 84bc7a3e3 |
| RFB | the 234 cases of the d23072f9 and 44a4ad06 slices, one image, mustpass order (fbo.invalidate, fbo.msaa, fbo.render) | `818edc6da32166dd6d24af5168beb88f5f433fbc078ee73c7493e60e803cda08` | 84bc7a3e3 |

The session ran the watchdog image first (`docs/notes/reterminal-cm4.md`):
`gl_test` with `CONFIG_V3D_GL_TEST_CASE=66` (`tools/cts/common-images.sh
--cases 66 reterminal tools/cts/common-tree.txt <dir> GT`, built at 84bc7a3e),
then RUB, then RFB, each with `RUN_BOUND=3600 tools/board.sh reterminal run
<zephyr.bin> <records> <LABEL>` and `BOARD_UART=file:<path>`, the file filled
from the farm's `reterminal-console` through `tools/console_unescape.py
--json`. Each run came back to Linux through the PM watchdog (a new boot_id);
no run needed a person.

## Verdict lines (as `tools/board.sh` printed them)

```
board.sh reterminal gltest rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:gl_test_case resets=0 record=absent back_after=303s measured_on=reTerminal(CM4)
board.sh reterminal RUB rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_0 resets=0 record=absent back_after=345s measured_on=reTerminal(CM4)
board.sh reterminal RFB rc=0 verdict=done boot=tryboot row boot_verdict=complete result=legacy:v3d_deqp_DONE resets=0 record=absent back_after=341s measured_on=reTerminal(CM4)
```

The images' end lines:

```
v3d_deqp: build 84bc7a3e3 DONE, all passed: 11 cases, P 11 F 0 R 0 N 0 other 0
v3d_deqp: build 84bc7a3e3 DONE: 234 cases, P 126 F 70 R 0 N 38 other 0
```

## Reading

- RUB: the 11 cases pass alone, as the 10 of them that UB3 printed after its
  record deadline did.
- RFB runs the 234 cases on one GL context in mustpass order, so every
  `fbo.render` case runs after the 201 `fbo.invalidate` and `fbo.msaa` cases,
  as in the tree image FB4 and in image O5 of `-fboorder5`. The earlier
  newest results of these cases mixed contexts (some cases alone or after a
  short prefix: `-fboorder1/2/3/6/7`, `-fbods`), so this image's Fail count is
  higher than theirs; the difference is the order effect those slices
  studied, not a change of the code. A case that fails here and passed alone
  there is in the families `v3d-fbo-render-depth-stencil` and
  `v3d-fbo-render-color` (`tools/cts/pi4-gles3-families.txt`).
  Against those earlier results, 26 cases went from Pass to Fail (fbo.render:
  recreate_depth_stencil 11, shared_depth_stencil 10, stencil_clear 3,
  recreate_color 1, shared_colorbuffer_clear 1) and no case changed otherwise.

This slice supersedes the d23072f9 and 44a4ad06 rerun slices for the whole
tree's state at one commit (`replaces=` in slice.txt); those slices stay as
the record of the order study.
