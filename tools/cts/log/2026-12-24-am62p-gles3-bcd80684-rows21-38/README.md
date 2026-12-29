<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# AM62P dEQP-GLES3 tree rows 21-38 (images 22-39) at bcd80684

commit: bcd80684379b4b0cb931a641aa9dedfbd8a8e703

Plan #337 item tree-r21 (issues #313, #1285): the fourth part of the whole-tree dEQP-GLES3 run on one origin/main commit, on the Verdin AM62P (PowerVR BXS-4-64), 2026-12-24 07:43 to 08:16 (board clock, UTC). The commit is the one of the first part, `2026-12-11-am62p-gles3-bcd80684-rows00-05`. The rows are `texture.filtering.2d`, `2d_array` and `3d`: row 21 (img22) holds 2d, 2d_array and `3d.combinations`; rows 22-38 (img23-img39) are `3d.formats` and `3d.sizes`, with each `*_linear_mipmap_linear` case in an image of its own (#1285).

Commands, from a checkout of the commit: the two lines `TREE_ROWS=21-38 RUN_BOUND=900 tools/cts/board-stage.sh am62p gles3` prints and runs, run one after the other so the board lease was not held during the image build: the image line (`DEQP_MODULE=gles3`, `TREE_ROWS`, `DEQP_WORK` = the gles3 stage 1, `tools/cts/am62p-deqp-images.sh tools/cts/am62p-gles3-tree.txt`), then the board line (`BOARD_BOOT=uboot-mmc`, `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`, `RUN_BOUND=900`, `RETURN_BOUND=240`, `TREE_IMAGE_DIR`, `TREE_TAG`, `TREE_ROWS`, `tools/board.sh am62p tree`), then `tools/cts/board-stage-lossy.py` over the record (no done_lossy row in 18). `DEQP_PVR_NATIVE_3D`, `DEQP_PVR_NATIVE_ARRAY`, `DEQP_PVR_INSTANCE_DIVISOR` and `YAKOGL_MSAA_FBO` unset, so the library and gles3 defaults apply: every image printed `pvr_native_3d=1`, `pvr_native_array=1` and `pvr_native_cube=1`. Gles3 stage 1: VK-GL-CTS 93bca01, built by `cts-build-zephyr.sh MODULE=gles3`. The rows ran in table order, the 3D rows after row 21's 2D part.

Images (zephyr.bin sha256, build line `tree=bcd806843 table=6c5b8a70`):

```
img22-bcd80684 599f523c7477933ab62765cadf96340c5e706487d6c999b17e2012445bcc1a63
img23-bcd80684 4c93059591e8bb971d73942a9b68a17c6df5294c9f64f209b220fa09cedd76ab
img24-bcd80684 bd723c1a5368ff4d7aa8952489004034d3b8d8aadaa378ae7b69e91630896358
img25-bcd80684 8d18ff25892afd3711b7bb3b96de5c32bd5d961ebbc744b976c1910e4067b408
img26-bcd80684 6f6d1b9f46e7931afcaceac9bef9777c0b59b0ffa869c08a4ac03d6eb5a1f702
img27-bcd80684 63c360619f6b48fc822c464b9b37f0347bc537ded0b00dbff7211d4028019f81
img28-bcd80684 c7c7e7be683407fb4e7265b11b4656dab9e671616c92200b714f1c786ecce54e
img29-bcd80684 f764e53af0e1efe690265d287ea70614c6c5e84724cfbc7ac968f832891e2ab7
img30-bcd80684 822077484b5de30114184b2b5761d75f1f98b0b768b828a8ebbc532ce78d42d4
img31-bcd80684 b66f8c17cee6ccb96679bbd9942c285968bf23eae9282f6c0ce37872d5ae06f4
img32-bcd80684 12600eb6cdd2e4763f88efe456614a2d7b80dfd54cda9f892debffcf7e7f761f
img33-bcd80684 3c9a8132eeb52d2fecc1d027761484274fc2c71763f35ea05841fdd644d2ef06
img34-bcd80684 2c8eaff082bc5008dfd4126751f83ef6d94c6f0d13a542aa03242f9aa97143e0
img35-bcd80684 ad1954713a3c1a77c8a5b3e68eddd18509d12f73e79e0d42b9f75b392f5d7f2d
img36-bcd80684 806c9496d65fa73c70a828a66acd15c0039e951104b47962c23acd98f01e7d16
img37-bcd80684 704375e72e54315766db893af82ff30ae93d9dcef6801175aa20766e37fe2118
img38-bcd80684 65ac8bce3e3ce7e67a62ff85bcec37ecbc4eb8c0c1ea5a29693503ce2959bc11
img39-bcd80684 96b0658c589e76f6eb89ebfece472f77263b3edc25c52f75d070dc1dd4133e3c
```

## Verdict lines (tools/board.sh, verbatim)

```
board.sh am62p img22-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=138s
board.sh am62p img23-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=111s
board.sh am62p img24-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=86s
board.sh am62p img25-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=76s
board.sh am62p img26-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=85s
board.sh am62p img27-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=87s
board.sh am62p img28-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=87s
board.sh am62p img29-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=88s
board.sh am62p img30-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=87s
board.sh am62p img31-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=87s
board.sh am62p img32-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=86s
board.sh am62p img33-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=83s
board.sh am62p img34-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=94s
board.sh am62p img35-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=90s
board.sh am62p img36-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=89s
board.sh am62p img37-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=75s
board.sh am62p img38-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=78s
board.sh am62p img39-bcd80684 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=legacy:deqp_summary resets=0 record=absent back_after=74s
```

Each image ended with its own `deqp: summary` with 0 cases left without a result. Every row boots its image through U-Boot and resets back into Linux, so the board reboots once per row by design; no other reboot happened. No row was run twice and no row is left unrun.

## #1285 (texture.filtering.3d) per row

No row hung: no GPU reset or recovery line on any console, no RTI watchdog reset, every row `verdict=done resets=0`, back in Linux 74 to 138 s after the reboot. Each single-case `*_linear_mipmap_linear` image finished its case within about 2 s of the dEQP start.

| row | image | content | hung |
|---:|---|---|---|
| 21 | img22 | 2d, 2d_array, 3d.combinations | no |
| 22 | img23 | 3d.formats, all but the isolated cases | no |
| 23 | img24 | 3d.formats.r11f_g11f_b10f_linear_mipmap_linear | no |
| 24 | img25 | 3d.formats.rgb10_a2_linear_mipmap_linear | no |
| 25 | img26 | 3d.formats.rgb565_linear_mipmap_linear | no |
| 26 | img27 | 3d.formats.rgb5_a1_linear_mipmap_linear | no |
| 27 | img28 | 3d.formats.rgb9_e5_linear_mipmap_linear | no |
| 28 | img29 | 3d.formats.rgba4_linear_mipmap_linear | no |
| 29 | img30 | 3d.formats.rgba8_linear_mipmap_linear | no |
| 30 | img31 | 3d.formats.rgba8_snorm_linear_mipmap_linear | no |
| 31 | img32 | 3d.formats.srgb8_alpha8_linear_mipmap_linear | no |
| 32 | img33 | 3d.formats.srgb_r8_linear_mipmap_linear (NotSupported) | no |
| 33 | img34 | 3d.formats.srgb_rg8_linear_mipmap_linear (NotSupported) | no |
| 34 | img35 | 3d.sizes, all but the isolated cases | no |
| 35 | img36 | 3d.sizes.128x32x64_linear_mipmap_linear | no |
| 36 | img37 | 3d.sizes.32x64x16_linear_mipmap_linear | no |
| 37 | img38 | 3d.sizes.3x7x5_linear_mipmap_linear | no |
| 38 | img39 | 3d.sizes.4x8x8_linear_mipmap_linear | no |

The not-pass cases are the `srgb_r8` and `srgb_rg8` formats of 2d, 2d_array and 3d, NotSupported (the two sRGB R8/RG8 extensions are not claimed); `cases.tsv` lists them. There is no Fail.

Board state: the files under the board's boot directory were hashed before and after the session and are byte for byte the same; the staged one-shot images were removed by the runner (read back); the runner's U-Boot variable `yako_file`, which the runner leaves at the last staged image, was put back to its value from before the session and the whole environment then compared equal.

Redaction: the consoles carry U-Boot's boot device node in its `Booting bootflow` line as `<bootdev>`, and the Toradex banner's SoM and carrier serial numbers as `<serial>` (`tools/cts/console-redact.py`, `tools/cts/imx95-redact-check.py --fix`). `imx95-redact-check.py --check` is clean over this slice.
