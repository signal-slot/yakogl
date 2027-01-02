<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P gltest at 6621a7a0

## What ran

Commit `6621a7a056eb5a8915af528d520cdd77f88337dd` (on origin/main), the
board-common-am62p stage on the Verdin AM62P:
`tools/cts/board-stage.sh am62p common` (`BOARD_BOOT=uboot-mmc`).
GT image sha256 `34b6db49ddac4f705c630ab4d177a8816bc7ad478cfb27a8150a4376a848652c`,
`YAKOGL_SAMPLE_TREE=6621a7a05 YAKOGL_SAMPLE_TABLE=6c5b8a70`.

`board.sh` captured the console from the leased serial bridge itself.
`cases.tsv` is read from the console by `tools/cts/slices.py cases`; the board's
serial numbers are replaced by `<serial>` in the console.

    board.sh am62p GT rc=4 verdict=failed boot=uboot-mmc row boot_verdict=done result=legacy:gl_test_all resets=0 record=absent back_after=87s

## The failure: case 14 `api`

`GL error 0x502 in glTexSubImage2D` (twice), then `GL error 0x502 after draw 2`.
`case_api` (`driver/tools/pvrlab/gl_test.c`) uploads `GL_RGB` sub-images into
the `GL_RGBA` texture of `make_quadrant_texture`. OpenGL ES does not allow that
pair, and since commit `335324890` (an ancestor of this one) the library
answers `GL_INVALID_OPERATION`. The case is what is wrong, not the refusal.
