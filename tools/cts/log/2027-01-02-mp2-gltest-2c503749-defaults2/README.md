<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# STM32MP257F-DK gl_test with the MMU setup words and the realigned internal programs, 2c503749, two boots of each list

Plan #629 item gltest-defaults-run, part 1, ROADMAP stage 5, issue #1281.
Measured on the STM32MP257F-DK. Question: do two changes that had only host
checks for this draw correctly?

| change | verdict |
| --- | --- |
| `bb5086502` the back end's own clear and mipmap programs start on 256 bytes | no case is worse for it |
| `d4e1a783f` the MMU setup sends two more words by default on this part | no case is worse for it |

Against `../2027-01-02-mp2-gltest-dc8a62f8-defaults/` (the same 177 cases):

| case | there | here | cause |
| --- | --- | --- | --- |
| 14 `api` | pass | **fail** | `335324890`, neither of the two changes ("Case 14") |
| 216 `mipchains` | fail, passes with a 32 MiB heap | pass with both heaps | `a6430a516`, by its description |
| 250 `miplevels` | fail, passes with a 32 MiB heap | pass with both heaps | `a6430a516`, by its description |
| the other 174 | | the same verdict | |

Beyond the verdicts, every check line (read-back pixels, GL state) of every list
and boot is the same as there, apart from these three cases.

## What ran

Commit: origin/main `2c503749`, clean tree (`sample: build tree=2c5037493` on
each console); Zephyr `af17c0c8`, SDK 1.0.1. `west build -p always -b
stm32mp257f_dk/stm32mp257fxx/a35 driver/samples/zephyr/gl_test --
-DZEPHYR_MODULES=<tools/cts/zephyr-modules.sh> -DYAKOGL_DIR=<yakogl>
-DYAKOGL_WERROR=ON '-DCONFIG_GL_TEST_MP2_CASES="<list>"'`, plus for `clears`,
`vertex`, `programs` and `heap32m` `-DCONFIG_YAKOGL_STM32MP2_LIFETIME_S=300`, and
for the first three of them `-DCONFIG_GL_TEST_PANEL=1
-DCONFIG_GL_TEST_MP2_PANEL_HOLD_S=25`.

| image | cases | zephyr.bin sha256 |
| --- | --- | --- |
| set | the 50-case regression set, `SET_ORDER` | `75b85e97db78b81592e315c85a279e864fd4ae398ae07a73c44abed118300e42` |
| clears | 66,67,102,103,107,260,162,167,168,169,177,178,179,215,216,277,106,163,165,171,202,204,245,62,53,55,38,119,180,250,266,196,210 | `f22f14f2f5d8d57a9ef8caf8d0811569a50c62db6b2cb4cba1d863625c55e5ad` |
| vertex | 0,63,86,141,221,243,238,239,240,278,230-237,51,52,54,56,57,176,205,203,209,97,65,129,149,27-33,35,36,37,82,83,84,89,69,127,164,273,91,64,105,206,112,113,114,85 | `d804e41e8337a8bd6a6791a647aff2208127f8d6c0268e378bd5bee04738b6d3` |
| programs | 68,70-81,87,98,100,101,104,108,116,117,120,121,122,128,126,132,138,142,148,150,166,212,213,284,264,90 | `17ec4f912cd5980daa1f6f78877045bb9120dbb89a6deb45b8cf857c16cf91f7` |
| heap32m | 216,250 with `-DCONFIG_COMMON_LIBC_MALLOC_ARENA_SIZE=33554432` | `da95dfd236b5f848eaed02fe335fc8541c88c404fae923f1bf4c3fa8e4d6c8fb` |
| control-62f987216 | 14, at `62f987216`, the parent of `335324890`: has `bb5086502`, not `d4e1a783f` | `43ec805f75a664aa0c9e0836dcbf1a8961bd0f3c0ef89aa69600202cdb5c8c56` |
| control-335324890 | 14, at `335324890`: still without `d4e1a783f` | `f2dc12fabec37df5142e2e2512f09c7389cf1784f7b15593a1e677a3b63a49f3` |
| control-20006a6ed | 14, at `20006a6ed`, the parent of `d4e1a783f` | `9b37ce4c77f769d206874694ab0e4caeb9dd9d74b31a74daf907ee7d844f7fef` |

Run, one session an image, from the board's own microSD: `BOARD_CONSOLE_LOG=<file>
tools/mp2s_session.sh --count 2 --image-line 'mp2: board: run over: PSCI
SYSTEM_RESET at [0-9]+ ms' <build>/zephyr/zephyr.bin` (`--count 1` for the
controls; `BOARD_HOST` from the lease, `MP2_SUDO` empty). The earlier slice used
the one-shot runner with the console read back from the card; here the console
is the leased serial line and the images have no SD console option.

`cases.tsv` and `slice.txt` come from `tools/cts/mp2-gltest-diff.py --slice` over
the eight runs of the first four images. `heap32m` and the controls are not in
`cases.tsv`.

Not run: the earlier slice's `solo` image (216 and 250 alone with the default
heap; it asked whether they fail without the cases before them, and they now
pass in `clears`) and its `control` (the parent of `df5214965`, a change of that
slice). Left out as there: 262 (in `../2027-01-02-mp2-gltest-2c503749-vsfs-draws/`,
its terrain arms), 246, log-only measurements and the cases that need a 4x option.

## Verdicts

Every image boot of the four lists and of `heap32m` has the same last lines in
both boots:

```
set       gl_test: all: 1 of 49 cases failed (48 passed; 0 timed out; first failure case 14 at index 16; second failure case -1; 1 skipped, first skip case 16)
clears    gl_test: all: 0 of 33 cases failed (33 passed; 0 timed out; ...
vertex    gl_test: all: 0 of 57 cases failed (57 passed; 0 timed out; ...
programs  gl_test: all: 0 of 37 cases failed (37 passed; 0 timed out; ...
heap32m   gl_test: all: 0 of 2 cases failed (2 passed; 0 timed out; ...
```

The runner, in the same order, then the controls:

```
set                VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record   mp2s-session: PASS
clears             VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record   mp2s-session: PASS
vertex             VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record   mp2s-session: FAIL record
programs           VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record   mp2s-session: PASS
heap32m            VERDICT: PASS 2 image boot(s) then Linux, 3 boot(s) in the record   mp2s-session: PASS
control-62f987216  VERDICT: PASS 1 image boot(s) then Linux, 2 boot(s) in the record   mp2s-session: PASS
control-335324890  VERDICT: PASS 1 image boot(s) then Linux, 2 boot(s) in the record   mp2s-session: PASS
control-20006a6ed  VERDICT: PASS 1 image boot(s) then Linux, 2 boot(s) in the record   mp2s-session: PASS
```

**`FAIL record` of `vertex` is the session operator's, not the board's.** The
console file was not fed on to Linux's login line within the watch's 60 s, so
the runner found `no login prompt in raw.log`. Both image boots are whole in the
record, the board was in Linux, and the login line is in the console read
afterwards. The runner undid its changes; it does not compare the environment
and `/boot` after a failure, so that was done by hand against the next session's
first listing: `mp2s-env: restored`, `mp2s-boot: same: 25 files`.

No console has a GPU recovery. The stall dump at the end of `set` is what the
image prints after any failed case; it says `NOTHING PENDING`. `set` counts case
16 as both run and skipped, as before.

## Case 14

`GL error 0x502 in glTexSubImage2D`, twice, then `gl_test: GL error 0x502 after
draw 2`, and the case stops there.

| image | `bb5086502` | `335324890` | `d4e1a783f` | case 14 |
| --- | --- | --- | --- | --- |
| dc8a62f8 (the earlier slice) | no | no | no | pass |
| control-62f987216 | yes | no | no | pass |
| control-335324890 | yes | yes | no | fail |
| control-20006a6ed | yes | yes | no | fail |
| set | yes | yes | yes | fail |

So the aligned programs alone do not break it, and it fails before the setup
words come in. `335324890` lets `glTexSubImage2D` take only the format and type
pairs of ES 3.0 for the texture's internal format. The case (`case_api`,
`driver/tools/pvrlab/gl_test.c`) uploads two `GL_RGB` sub-images into a `GL_RGBA`
texture, which that commit refuses. The AM62P shows the same failure
(`../2027-01-02-am62p-gltest-6621a7a0/`), whose README finds the case wrong, not
the refusal.

## Which cases cover which change

- **Internal programs.** They are three: the clear's vertex and fragment program
  and the mipmap fragment program. The back end draws with them where the resolve
  engine cannot do the work: mipmap chains (216, 250) and scissored, masked and
  window clears (5, 9, 13, 58, 59, 66, 102, 103, 107, 172, 173, 260). The image does not print program addresses;
  that they start on 256 bytes is held by host tests.
- **Setup words.** They are sent once in each boot, before the first draw, so
  every case runs with them. That they act on this image's build is seen in the
  `vsfs-draws` slice of the same commit, where the shader counters count.

## On the screen

After the suite of `clears` the KVM showed the sample's three bars (red, green,
blue, sharp edges, dark around them) in the 1280x720 window. Case pictures are
64x64 or offscreen and are judged by read-back.

## Also seen

Case 90 logs 380 refused frees (2060 KiB kept), the same numbers as in the
earlier slice.

Afterwards the board ran OpenSTLinux, with its U-Boot environment and `/boot` as
before. The date is the host's (UTC).
