<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# dEQP-GLES3 on the Verdin i.MX8M Plus (GC7000UL): board recipe

**The campaign commit is `9bc82915`** (`9bc82915e06367b46e3a62b644dbf2bb659d72ad`, an `origin/main` commit). All 133
entries of `tools/cts/imx8mp-gles3-tree.txt` (42,810 cases) are recorded at that one commit, as slices named
`tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rowsAA-BB` ("Running a GLES3 slice session", step 1:
`HEAD8=9bc82915`), built from its image and run with the integration tip's scripts. The campaign was finished, not
restarted at a current main; the reason is in "Why the 9bc82915 campaign is finished and not restarted" below.

**Two boards, one commit.** The Verdin i.MX8M Plus left the farm on 2026-11-16 (no return date). Three slices were
recorded on it before that (plan #316 items s01, s03, s04): `2026-11-imx8mp-gles3-9bc82915-rows01-13`, `-rows17-34`
and `-rows35-51`, table entries 0-12, 16-33 and 34-50 (48 of 133, 28,459 mustpass cases). Entries 13-15 and 51-132
(14,351 cases) were measured on the Armadillo-X2 (same i.MX 8M Plus and GC7000UL), from an image of `9bc82915`
built with `IMX8MP_BOARD=x2`: the slice directories `2026-11-imx8mp-gles3-9bc82915-rows14-16` (entries 13-15) and
`2026-11-imx8mp-gles3-9bc82915-rows52-57` ... `-rows129-133` (entries 51-132; one directory per slice, listed by
`imx8mp-gles3-sessions.py --x2`, "Running on the Armadillo-X2: the 9bc82915 slices"). Every X2 slice says in
its README that it was measured on the Armadillo-X2. Per-slice board times are in the slice READMEs, not here.

A restart at `05769bf2` was built on the host only (its image and footprint are in section 2) and is **not part of
the campaign**: the slice directories named `...-05769bf2-...` (and `2026-11-imx8mp-gles3-x2-05769bf2-...`) are
not inputs of the `9bc82915` merge, and `imx8mp-gles3-merge.py --check` refuses them beside `9bc82915` slices.

Every verdict line, record word and tally line this file expected has been seen; what the sessions measured
instead of what was unverified is stated in the sections below. Board results are recorded under
`tools/cts/log/<date>-imx8mp-gles3-<slice>/`; open work is issue #2 of signal-slot/yakogl. The commands
are the existing gles2 ones plus the gles3 switch.

For a board session read "Running a GLES3 slice session" (after section 4), then "Running a GLES3 slice on the
Armadillo-X2": the Verdin is gone, so the sessions follow the X2 procedure, and each of its rows is a row of
this campaign, recorded as measured on the Armadillo-X2.

## What is in the tree

`tools/cts/imx8mp-gles3-tree.txt` has 133 table entries. Together they cover the 42,810 cases of
`tools/cts/gles3-mustpass.txt`, and each case is matched exactly once. The longest entry is 1,868
characters (the limit is 2,035: `arg[2048]` in `case_argument()`, `driver/samples/zephyr/deqp/src/main.cpp`).
The limit on entries is 256, because the selector is masked to 8 bits. The file is generated:

```sh
python3 -I tools/cts/imx8mp-gles3-gen.py > tools/cts/imx8mp-gles3-tree.txt
python3 -I tools/cts/check-imx8mp-gles3-tree.py -q
```

```
mustpass 42810, entries 133 (max 256), longest entry 1868 chars (max 2035), largest entry 1000 cases, matched exactly once 42810
OK
```

Without `-q`, the checker prints one line per entry: `entry <i> <chars> chars <n> cases <first pattern>`.
Row `e<i>` of the board run is entry `<i>`.

**Sizing.** The budget is mustpass cases per entry. One boot runs one entry, and the WDOG1 window is 600 s
(`CONFIG_GC_BOARD_WDOG_SECONDS=600`, `driver/samples/zephyr/deqp/boards/verdin_imx8mp_mimx8ml8_a53.conf`).

| group | cases per entry |
|---|---|
| shaders | 1,000 |
| shaders.random | 600 |
| other groups | 800 |
| ubo | 600 |
| fragment_ops | 500 |
| fbo, fragment_out | 400 |
| transform_feedback | 300 |
| texture | 150 |
| texture.shadow | 80 |
| texture.format | 40 |
| texture.size | 30 |
| texture.filtering.3d | 20 |

Where the numbers come from:
- `tools/cts/RESULTS.md` §1r (AM62P) ran up to 2,000 shader cases per image inside 600 s.
- On the AM62P, the image holding texture.filtering .. texture.size outlived the window. `filtering.3d.*`
  took about 19-25 s a case and ran in images of 22 cases. At 20 per entry that is about 500 s, before
  any slowdown on the GC7000UL.
- The GC7000UL's own GLES2 table ran up to 1,900 shader cases per entry (`shaders.loops.*`), but its texture groups
  needed 36-192 cases per entry (`tools/cts/imx8mp-full-tree-29460f96.results.tsv`).

These are estimates, not measurements; measured, they are roomy. Of the 48 recorded entries none ended at
the watchdog and none was re-split: 44 of them ran in 45-105 s from reboot to ssh (Linux's own boot
21-38 s inside that), and the four `shaders.arrays` / `shaders.builtin_functions.precision` /
`shaders.conversions.vector_to_vector` entries took 91-338 s (e27 194 s, e29 91 s, e25 273 s, e26 338 s).
`fbo.blit.conversion` (e4, e5: 69 s and 64 s) and `fragment_ops.blend` (e10-e12) needed no split; the
texture groups (the reason for the 20-150 case budgets) are entries 51-132, recorded on the Armadillo-X2 (`tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows52-57` to `-rows129-133`). If an entry
ends at the watchdog, split it: lower that group's budget in `imx8mp-gles3-gen.py`, regenerate the table
and run the checker again. You can tell a watchdog end because the record's `begun` is less than the
entry's mustpass count and `back_after` is near 600 s plus the boot. e26 is the one recorded entry with
cases that never began (123 of its 623) and it is not a watchdog end: it stopped at 338 s with
`verdict=done` and a complete record, the same word for word on a rerun (its slice README, "e26 ends
early"). The 2048x2048 cases can end a run with GL_OUT_OF_MEMORY in the 64 MiB carveout (see the board
conf); no recorded entry reached that.

`lifetime.*` (56 cases) is entry 22 on its own. On the AM62P its init dies, because transform feedback is
missing (RESULTS.md §1r), so isolating it means a crash there costs no other cases. The patterns are
dEQP filters over the whole dEQP tree, so a row can also begin a few cases that are not in the mustpass.

## Environment

The same as for gles2 (`tools/cts/imx8mp-env.sh`): `ZEPHYR_WS`, `ZEPHYR_VENV`,
`ZEPHYR_SDK_INSTALL_DIR` and `IMX8MP_OUT`. You also need `DEQP_STAGE1`. Give gles3 a directory of its own,
because the gles2 directory holds the gles2 libraries and stage 2 links what it finds there. On the board
side, set `BOARD_HOST=<user@host>` from the environment (never write it into a file) and
`BOARD_BOOT=uboot-mmc`. `HAL_NXP_DIR` (the hal_nxp checkout) is not read by the build scripts; the
preflight and `tools/check.sh` check it. `BOARD_UART` (the console) is optional for `board.sh`. Sessions run
with it **unset**; the preflight reports that as `FAIL BOARD_UART is unset`, which is expected then and is not a
reason to stop. See "Capturing the console".

**What the read-only probe of 2026-11-15 found.** The board answers over ssh (key login, `sudo -n`), and
images are staged under `/boot/yakogl` on the eMMC's user-area filesystem (`STAGE_DIR` in `board.sh`, a directory the runner makes and removes again; U-Boot
loads from it, see "Before a session: boot route check"). The farm now lists a console resource for the board,
but in that probe it delivered no output. So `BOARD_UART` stays unset, nothing is captured, and the SNVS record
("How records are read") is the authority for every verdict. `BOARD_UART` is set only after a person confirms
that the console delivers text.

## 1. Stage 1 (once per VK-GL-CTS revision, about 1.9 GB)

The VK-GL-CTS checkout is pinned at `93bca01861b0e3ef3c387027a9791e6d065f900c` (the `DEQP_WORK` entry of
`tools/cts/deps.toml`). It needs its external sources too (`external/fetch_sources.py`), and
`cts-build-zephyr.sh` reads the checkout from `CTS=` (its default is a path in your home directory):

```sh
git clone --no-checkout https://github.com/KhronosGroup/VK-GL-CTS <deps>/VK-GL-CTS
git -C <deps>/VK-GL-CTS checkout --detach 93bca01861b0e3ef3c387027a9791e6d065f900c
(cd <deps>/VK-GL-CTS && python3 external/fetch_sources.py)
export ZEPHYR_WS=<west workspace> ZEPHYR_VENV=<workspace>/.venv \
       ZEPHYR_SDK_INSTALL_DIR=<zephyr-sdk-1.0.1> IMX8MP_OUT=<out> CTS=<deps>/VK-GL-CTS
tools/cts/imx8mp-deqp-stage1.sh gles3     # = DEQP_MODULE=gles3 DEQP_STAGE1=<out>/deqp-stage1-gles3
```

The `gles3` argument uses `$DEQP_STAGE1_GLES3` if set, else `$IMX8MP_OUT/deqp-stage1-gles3`. The script also
exports `ZEPHYR_SDK` (from `ZEPHYR_SDK_INSTALL_DIR`) and `-O2` flags, which `cts-build-zephyr.sh` needs.
Measured: 453 ninja steps, about 15 minutes on a 12-thread worker, 2.0 GB. Each of the three slice sessions
rebuilt it in about 5 min on 4 cores (`rc=0`, last step `[453/453] Linking CXX static library
modules/gles3/libdeqp-gles3-package.a`), and the two libraries' shas are the same on every host
(`132944 2fff5184…b2e8`, `12732236 7b842c95…85cc`): the stage 1 is host-portable for one VK-GL-CTS pin. A
fourth build (this file's figures rechecked at `e6e68ff7`, 2026-11-16) took 453 steps and 685 s on a 4-core /
7 GiB worker, `rc=0`, `$IMX8MP_OUT/deqp-stage1-gles3` 2.1 GB — the CTS checkout and its externals are most of
that weight, so the "~1.9 GB" of the heading is the libraries plus the checkout copy. A fifth build, for the
campaign commit `05769bf2` (2026-11-17, 4 cores), took 453 steps and 264 s, `rc=0`, 2.0 GB, in a stage 1
directory of another path (`$DEQP_STAGE1_GLES3` set outside `$IMX8MP_OUT`), and its two libraries came out
**different**: `132928 161bc82a…fe5d` and `12731580 5c31af15…2d37`. The libraries carry the absolute path of
their copied sources (`__FILE__` strings such as `<stage 1>/cts/modules/gles3/tes3InfoTests.cpp`), and the
table image links them in: that build's `zephyr.bin` holds its stage 1 path 81 times. So the shas above are
the same for one VK-GL-CTS pin **and one stage 1 directory path**; on a host whose path differs, the
libraries and `zephyr.bin` differ by those strings, and a slice README quotes its own shas. One caveat for a rebuild
after a killed run: `cts-build-zephyr.sh` discards west's output (it never lands in the log), and a `flags/` directory left
half-written by a run killed during the devicetree step makes the next configure die in `gen_defines.py`
(`EOFError: Ran out of input` from `edt.pickle`) with no explanation in the log. Remove
`<stage 1>/flags` (and the log) and run it again; the same command in a clean directory configures in about
17 s.

This exports `MODULE=gles3` to `tools/cts/cts-build-zephyr.sh` (the VK-GL-CTS pin above, with the same
patches as gles2). The log goes to `$IMX8MP_OUT/deqp-stage1.log`, the same file as for gles2.

Expected: `rc=0`, and `<out>/deqp-stage1-gles3/build/modules/gles3/libdeqp-gles3-package.a` exists. Stage
2 refuses to run without it. With no `DEQP_MODULE` (or `DEQP_MODULE=gles2`) the script does what it always
did.

## 2. Build the table image (stage 2)

```sh
HEAD8=$(git rev-parse --short=8 HEAD)
tools/cts/imx8mp-deqp-build.sh --gles3 es3-$HEAD8 'dEQP-GLES3.info.*' --table tools/cts/imx8mp-gles3-tree.txt
# (--gles3 = DEQP_MODULE=gles3 and DEQP_STAGE1=$DEQP_STAGE1_GLES3, default $IMX8MP_OUT/deqp-stage1-gles3)
```

What this adds:
- `-DDEQP_MODULE=gles3 -DCONFIG_DEQP_REPORT_ES2=n -DCONFIG_YAKOGL_REPORT_ES2=n`. Both are needed. The
  sample's CMake refuses gles3 when `DEQP_REPORT_ES2` is on. `YAKOGL_REPORT_ES2` is `default y`
  (`zephyr/Kconfig`), so turning off only `DEQP_REPORT_ES2` (which drops its `select`) still leaves the
  library reporting OpenGL ES 2.0, and dEQP-GLES3 does not run on an ES 2.0 context.
- `CONFIG_DEQP_CASE_TABLE`: the 133 rows joined by `;`, written to `$IMX8MP_OUT/es3-$HEAD8.table.conf`.

Expected output:

```
imx8mp: 133 table rows -> <out>/es3-<hash>.table.conf
rc=0
check-deqp-images: the dEQP image recipes build what conformance needs
```

The last line comes from `check-deqp-images.py --config <.config> --gles3`. It checks three things: the
in-process compiler is present, there is no precompiled tier, and neither `DEQP_REPORT_ES2` nor
`YAKOGL_REPORT_ES2` is `y`. Kconfig writes a disabled bool as `# CONFIG_X is not set`, so there is no `=n`
line to grep for. A line `check-deqp-images: FAIL ... CONFIG_YAKOGL_REPORT_ES2=y` (or `CONFIG_DEQP_REPORT_ES2=y`)
followed by `imx8mp: warning: not a conformance image` means that switch did not take effect, and the image
would report ES 2.0.

The image is `$IMX8MP_OUT/es3-$HEAD8/zephyr/zephyr.bin`. Name it after the commit it is built from, because
results are reported against that hash.

**Footprint.** The gles2 table image was 221,282,304 bytes in the 256 MiB `a53_ddr_section`
(imx8mp-plan1.md). Measured for the gles3 table image built from commit `6ddba20c` (`es3-6ddba20c`):
`zephyr.bin` 16,443,032 bytes (sha256 `a5213848…4620e4`). The sections of `zephyr.elf` (`zephyr.stat`):
text 11,472,896, rodata 3,521,708 (plus `.gcc_except_table` 402,623 and `.eh_frame` 987,504), data
52,477, bss 42,604,674, noinit 168,858,272. The noinit section holds the libc malloc arena,
`CONFIG_COMMON_LIBC_MALLOC_ARENA_SIZE=167772160` (160 MiB; the image sets
`CONFIG_HEAP_MEM_POOL_SIZE=0`), and 1,086,112 bytes besides.

Built three times at `9bc82915` on three workers, the same figures every time: `zephyr.bin`
`16443032 f9c80e52…4cfc`, `es3-9bc82915.table.conf` `38164 5b7a6123…b82f`, footprint 227909632. The bin is
byte-identical across hosts; only `zephyr.elf` differs per host (its debug paths: 41,869,168, 41,868,592
and 41,869,040 bytes, three different shas). So the elf's sha is that session's, not a campaign constant,
and a slice README quotes its own. One host printed the linker's `Memory region` header with no `RAM:` row:
the linker right-aligns the region names (`             RAM:     233912 KB …`) and the artefacts script's grep
was anchored at the line start, so the indented rows went unmatched; it now allows the indentation, and a
slice README that quoted the header alone quotes the RAM row from the same log. The footprint there is
unchanged, and `board.sh --dry-run` prints `footprint 227909632` whatever the linker printed.

The footprint `board.sh` checks is the AArch64 header's `image_size` (`nb_check_image` in
`tools/uboot-netboot-lib.sh`): Zephyr writes `_flash_used` there, the distance from `0x60000000` to the
end of `.last_section`, which this image links right after `.last_ram_section`. It is 227,909,632 bytes
(222,568 KB, the linker's `RAM` line), 84.9 % of the 256 MiB `a53_ddr_section`; `board.sh` refuses an
image whose `image_size` passes `0x70000000`, and on the `kexec-dev` route one larger than the crash
window. `CONFIG_KERNEL_VM_SIZE=0x20000000` (512 MiB) is twice the region, so it covers the image.

Rebuilt at `e6e68ff7` (2026-11-16, to recheck these figures against current main): stage 1 `rc=0`, 453 steps,
685 s on a 4-core worker, 2.1 GB; image `rc=0` in 165 s — `imx8mp: 133 table rows -> es3-e6e68ff7.table.conf`,
`check-deqp-images: the dEQP image recipes build what conformance needs`, `.config` with
`CONFIG_SERIAL/UART_CONSOLE/STDOUT_CONSOLE/PRINTK =y`, `# CONFIG_DEQP_REPORT_ES2 is not set`,
`# CONFIG_YAKOGL_REPORT_ES2 is not set`, `CONFIG_GC_BOARD_WDOG_SECONDS=600` — `zephyr.bin` 16,642,712 bytes
(sha256 `76fe4a4f…5b28`), `zephyr.elf` 44,557,320 bytes, the table fragment byte-identical to the campaign's,
linker `RAM: 233912 KB 256 MB 89.23%`, dry run `footprint 239525888`.

Built at the campaign commit `05769bf2` (2026-11-17, `IMX8MP_CONSOLE=1`, the stage 1 of section 1's fifth
build): image `rc=0` in 103 s, `imx8mp: 133 table rows -> es3-05769bf2.table.conf`, `check-deqp-images: the dEQP
image recipes build what conformance needs`, the three console lines in `.config`, both `REPORT_ES2` switches
`is not set`, configure stamp `pvr sample build: tree 05769bf2 table 6c5b8a70`. `zephyr.bin` 16,589,464 bytes
(sha256 `48c45b52…58f0`, path-dependent: section 1), `zephyr.elf` 43,918,584 bytes, the table fragment
`38164 5b7a6123…b82f` (byte-identical to the `9bc82915` campaign's: the table has not changed), linker
`RAM: 233860 KB 256 MB 89.21%`, dry run `footprint 239472640` (28,962,816 bytes below `board.sh`'s refusal).

Built at `140791b1` (2026-11-17, 4 cores, `IMX8MP_CONSOLE=1`, a stage 1 in `$IMX8MP_OUT/deqp-stage1-gles3`: 453
steps, `rc=0`, 2.0 GB, its two libraries `132944 2fff5184…b2e8` and `12732236 7b842c95…85cc`, the shas of the first
three builds): image `rc=0`, `imx8mp: 133 table rows -> es3-140791b1.table.conf`, `check-deqp-images: the dEQP
image recipes build what conformance needs`, the three console lines and `CONFIG_GC_BOARD_WDOG_SECONDS=600` in
`.config`, both `REPORT_ES2` switches `is not set`. `zephyr.bin` 16,667,288 bytes (sha256 `67719f5f…eecd`),
`zephyr.elf` 44,820,880 bytes, the table fragment `38164 5b7a6123…b82f`, linker `RAM: 233952 KB 256 MB 89.25%`,
AArch64 header `image_size` 239,566,848 (28,868,608 bytes below the refusal). This is not a campaign image: the
slices stay on `05769bf2`.

**The footprint grows with `main`.** Same table, same stage 1, same board conf: 222,568 KB at `9bc82915`,
233,912 KB at `e6e68ff7` — 11,344 KB more in the days between those commits, 84.90 % → 89.23 % of the region.
`board.sh`'s refusal is at `image_size` past `0x70000000` (268,435,456 bytes), so a campaign started at a
current main has about 28.9 MB left. Read the dry run's `footprint` line at the campaign commit before the
first slice, and re-read it whenever an image is rebuilt: the campaign's one commit is what makes the image,
the footprint and the records belong to each other.

## 3. Run the tree on the board

```sh
export BOARD_HOST=<user@host> BOARD_BOOT=uboot-mmc
TREE_IMAGE=$IMX8MP_OUT/es3-$HEAD8/zephyr/zephyr.bin \
  tools/board.sh imx8mp tree tools/cts/imx8mp-gles3-tree.txt records/imx8mp/es3-$HEAD8
# the same, with the table and the newest $IMX8MP_OUT/es3-*/zephyr/zephyr.bin filled in:
tools/cts/imx8mp-gles3-board.sh tree records/imx8mp/es3-$HEAD8
```

- **Preview:** `tools/board.sh --dry-run imx8mp tree ...` (with the same `TREE_IMAGE`; or
  `tools/cts/imx8mp-gles3-board.sh --dry-run tree <dir>`) prints the `DRY host$ ...` steps for every row and
  touches no board. Done for the built image (`es3-6ddba20c`, sha256 `a5213848…4620e4`): 133 rows
  `e00`..`e132`, selectors 0..132, `footprint 227909632`, and the same for each slice on its own image
  (`e00`..`e12`, `e16`..`e33`, `e34`..`e50`, selectors equal to the entry index, `footprint 227909632`).
- **Subset:** `TREE_ROWS=0-9` or `TREE_ROWS=57,60-66` runs only those rows.
- **Resume:** a row whose run directory already has an `INDEX.txt` is skipped.
- **`RUN_BOUND=800`** (what the three slices used). The imx8mp default is `RUN_BOUND=600`, the WDOG1 window
  itself, so a row that ran its window out would read as rc 5 before the board was back: 800 is the AM62P
  dEQP rule (600 + 60 + boot). No recorded row came near either bound (longest 338 s).
- **`BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`**: `board.sh`'s console tally and diff default to the
  gles2 list; a GLES3 run sets it to the gles3 list. It does not change the CRC name lookup, which reads
  both mustpass files (next section).

The three slices ran it as two passes over one directory: `NAMES=0` over the rows first, then the same
command with `NAMES` unset to run the name pages (see "Failing names").

Row *i* is run `e<i>` (`e00` .. `e132`) with SNVS selector *i*. The image reads the selector from the
SNVS (`gc_result.h`), runs table entry *i*, and resets through WDOG1 when it is done or after 600 s.

- A refusal (rc 3) is retried 60 times, 30 s apart.
- A board that does not come back (rc 5) stops the chain.
- Budget: 133 boots of about 50-700 s each, so several hours.

### How records are read

The image's own result channel is the SNVS record (the console is a second, separate channel; see
"Capturing the console" below). After every case the image rewrites its four-word SNVS DEQP record. After the
reset, `board.sh` reads the record back through Linux into `<run>/snvs.txt` and decodes it with
`yakogl-tools record --line`.

| word | contents |
|---|---|
| w0 | magic `594b` and the record kind in bits 8-15 (`08`, DEQP; the failure pages are `0a`) |
| w1 | `passed \| failed << 16` |
| w2 | `notsup \| other << 16` |
| w3 | `begun \| first-fail-CRC << 16` (`ffff` when nothing failed) |

A row's tally is `passed,failed,notsup,other,begun`. "No usable record" means the words were absent or
were not a DEQP record.

When a row has a failure, another status or a case without a result, `board.sh` boots it again as
`e<i>-p<page>` with selector `0x8000 | page << 8 | i`. Each of these boots reads six failing-case CRC-16s.
`NAMES=0` turns this off. Measured: a page boot runs the whole entry again (`main.cpp` masks the selector
`& 0xff`) before recording its six CRCs, so a page costs as much board time as the row does: 44-299 s in
the three slices (76 pages for 13 rows, 74 for 18, 7 for 17). Every page of a row carries the row's own
fail count in w0's low byte, and the failure sets were stable across all 157 reruns. `board.sh` reads at
most 40 pages (240 names) of a row: e25 (364 fails), e26 (277 fails + 1 other) and e29 (328 fails) were
left with counts and no names, because naming them would have named only part of the row and cost about
8 h of board time. Raise the limit, split the entry, or get a working console (next section) to name such
rows.

**Failing names.** `board.sh` maps each CRC to a name with `yakogl-tools record crc <c>`. Its case list
is `tools/cts/gles2-mustpass.txt` and `tools/cts/gles3-mustpass.txt` together and it matches a check
against every name in it, so a GLES3 table image's failures resolve as they are — kept only when they start
inside the row's own table entry (column 2). To search one module or another list only: `record crc <hex>
dEQP-GLES3.`, or `DEQP_CASELIST=<file>` to replace the list.

What the three slices measured, against what this section expected:

- **`crc:<hex>` does appear in `failing names`.** A CRC whose only resolutions lie outside the row's
  filter, or which resolves to no dEQP-GLES3 name at all, is printed as a CRC: rows01-13 e8 `crc:118d`,
  `crc:23fb`, `crc:579a`; rows17-34 e22 1, e23 1, e24 2, e27 14 such CRCs. They are the cases a row's
  wildcards also select outside the mustpass list (e8 +11, e22 +2, e23 +17, e24 +8, e27 +462 begun over
  mustpass).
- **A name check of two names can be equal and both are printed**, joined by `,` in one column: e9's CRC
  `ec9b` (`fbo.msaa.2_samples.rgb5_a1` and `fbo.render.recreate_color.tex2d_rg8ui_depth_stencil_rbo_depth24_stencil8`),
  e2's CRC `f305`, e19 1 pair and e27 2 pairs. e9's pair appears **twice** in the list, because two pages
  recorded the same CRC at two positions of the run (e09-p1, inside `fbo.msaa.*`, and e09-p9, inside
  `fbo.render.*`): the position in the list says which case it is, both cases fail. A row whose names
  exceed its fail count is made of these pairs, not of invented cases (e9: 114 names for 114 fails, 112
  single names plus the pair twice).
- **`merge.py --check` counts a collision group once per candidate** (step 13): in a `failing names` cell a
  comma-joined group of k names listed k times — one page per case — is read as those k cases, each named
  once, so e9's pair passes the check (the `case listed twice` failure over it is what merge did before
  `0dbcf131`). What merge still calls `case listed twice`: a plain name listed twice on its own, a collision
  group listed more than once per candidate, a collision candidate also named alone, and a case named in two
  entries. A group listed fewer than k times is left as listed: both candidates count, the ambiguity stands.
  The list is left as `board.sh tally` wrote it; the page positions in the slice README resolve the pair.
- e2's 24 fails show how a collision is settled from the pattern: they are exactly the six non-square
  matrix types of `default_vertex_attrib` in all four variants (6 x 4), so the pair is
  `mat4x2.vertex_attrib_4fv` and `mat4.vertex_attrib_4f` passes.

### Capturing the console

The Mallow carrier has an A53 console: Verdin UART_3 (i.MX8MP UART3, Linux `ttymxc2`), reached through a
serial bridge or a local device whose address comes from the environment (`BOARD_UART`; it is never written
into a file or a commit). **Sessions run with `BOARD_UART` unset.** The farm's console resource gave no output in
the read-only probe of 2026-11-15 (and no text in the three `9bc82915` sessions, below); `BOARD_UART` is set
only after a person confirms that the console delivers text. The commands in this recipe that show
`BOARD_UART=<local feed bridge>` are for that case only.
**Which UART, which baud (re-derived from the tree).**

- *UART:* the deqp image prints on i.MX8MP UART3, the Verdin UART_3 on the Mallow debug header X11
  (`driver/samples/zephyr/deqp/boards/verdin_imx8mp_mimx8ml8_a53.conf:7-9`;
  `tools/cts/imx8mp-console.conf:4-6`). The sample has no devicetree overlay for this board
  (`driver/samples/zephyr/deqp/boards/` holds overlays only for the Pi 4, AM62P and DK); `zephyr,console =
  &uart3` comes from the Zephyr board devicetree, which lives outside this repository. The image prints
  nothing unless built with `IMX8MP_CONSOLE=1` (`boards/verdin_imx8mp_mimx8ml8_a53.conf:28`,
  `CONFIG_UART_CONSOLE=n`, against `tools/cts/imx8mp-console.conf:9`).
- *Baud:* `board.sh` sets the capture side to 115200 8N1 (`tools/board.sh:1746`, `stty ... 115200 cs8 -cstopb
  -parenb raw -echo`). The image's own baud is the Zephyr board devicetree's `current-speed`, not stated
  anywhere in this repository, and `tools/cts/imx8mp-console-scan.py` assumes none (it reads text, see its
  header, lines 7-10). 115200 is therefore the expected value, not a confirmed one.
- *U-Boot:* which UART and baud U-Boot prints on is **not confirmed**; nothing in this repository states it.
  Do not take it to be UART3 at 115200 until a console shows its text.
- *A silent console.* The farm's console resource exists, but it gave no output on 2026-11-15, and nothing in
  the three `9bc82915` sessions either (below). The most likely reason is that the resource is wired to a
  UART other than UART3 (or to the header of another UART); a dead adapter or an open wire cannot be told
  apart from the host. A silent console therefore says nothing about the board: it does not mean the image
  is not running, and it is not a failed row.
- *Authority and first check.* The SNVS record ("How records are read") stays the authority for every
  verdict. s01 runs with `BOARD_UART` unset unless the console shows output first. Its first console step
  is read-only: with the board in Linux or U-Boot, open the console resource without sending a byte (no
  Enter, no marker line, no `stty` change on the board), watch for a few minutes across one reboot of the
  boot route check, and see whether any text arrives (U-Boot banner, kernel log or the image's `deqp:` lines).
  Text arrives: note which stage printed it, then `BOARD_UART` may be set after a person confirms it. Nothing
  arrives: leave `BOARD_UART` unset and carry on with the record path alone.

What the code does:

- **What the sample prints.** When a console is attached, the deqp sample (`deqp_log.c`) prints
  `deqp: <Status> <case name>` per case, `deqp: selector <n>`, `deqp: done: ...` and
  `deqp: summary: N cases begun, M with a result, K without` at the end (`main.cpp`).
  `tools/cts/deqp-uart-tally.py` reads that format.
- **The image sends it only when built for it.** `boards/verdin_imx8mp_mimx8ml8_a53.conf` sets
  `CONFIG_UART_CONSOLE=n`, so an image built without the switch prints nothing on UART3.
  `IMX8MP_CONSOLE=1 tools/cts/imx8mp-deqp-build.sh ...` adds the fragment `tools/cts/imx8mp-console.conf`
  (`CONFIG_SERIAL`, `CONSOLE`, `UART_CONSOLE`, `PRINTK`, `STDOUT_CONSOLE` = y; the board devicetree already
  has `zephyr,console = &uart3`) after the table fragment. Only the value `1` counts. Zephyr accepts the
  fragment: every slice's `.config` has `CONFIG_UART_CONSOLE=y`, `CONFIG_STDOUT_CONSOLE=y` and
  `CONFIG_PRINTK=y` (checked with `grep -E '^CONFIG_(UART_CONSOLE|PRINTK|STDOUT_CONSOLE)=y'` and reported by
  `imx8mp-gles3-artefacts.sh`'s `# CONFIG_DEQP_REPORT_ES2 is not set` / `# CONFIG_YAKOGL_REPORT_ES2 is not
  set` lines). What it does not yet give is readable output: see "What the three sessions measured" below.
- **What `board.sh` does.** With `BOARD_UART` set, an imx8mp `tree`/`run` on `uboot-tftp` or `uboot-mmc`
  probes the bridge (refusing when it is unreachable or busy) and captures the console into each run
  directory: a `host:port` bridge into `console.raw`, `console.ts` and the derived `console.txt`; a local
  device line by line into `console.txt` (`HH:MM:SS line`). With `BOARD_UART` unset nothing is captured and
  the run reads only the SNVS record, as before. A bridge takes one client at a time, so nothing else may
  hold it during a run.
- **Reading a capture.** `tools/cts/imx8mp-console-scan.py` lists GPU recoveries, watchdog stops and each
  row's board time; `board.sh` itself does not count GPU recoveries on this board (its `resets=` stays
  `absent`). See the procedure, step 10.
- **Names from a console instead of CRC paging.** The failing names are the `deqp: <Status> <case>` lines
  of the run's `console.txt` (`tools/cts/deqp-uart-tally.py` tallies them). Then `NAMES=0` can switch off the
  `e<i>-p<page>` boots (`board.sh` runs them only when `NAMES` is not `0`; each failing row costs an extra
  boot of the same table image per page of six CRCs). The tally still comes from the SNVS record. Lost
  console lines make a log incomplete (`board.sh` then says `done_lossy`, the tally script INCOMPLETE/MISSING);
  keep CRC paging for any row whose console log is not complete.
**What the three `9bc82915` sessions measured.** Each was built with `IMX8MP_CONSOLE=1`, each had the three `.config`
lines above, and `board.sh` captured `BOARD_UART` for every boot (`console.raw`, `console.ts`,
`console.txt` in each run directory): the leased console returned **no text at all**. One NUL byte
(`\x00`) at each board reset and nothing else — 89 bytes for the 89 boots of rows01-13, 78 for the first 78
boots of rows17-34. The adapter reported itself `connected` (115200 8N1, its own settings) the whole time.
Before the runs, a marker line written to the board's UART3 device from Linux (as root, several times) did
not arrive, and a bare Enter got no login prompt back although `agetty` / `serial-getty` was active on that
UART at 115200. `BOARD_UART` named a local feed bridge (`tools/am62p_netboot_uart.py feed`, the route for a
console the farm hands out as MCP tools only): whether a client outside the farm still holds the bridge's
data, or the UART_3 wiring is open, cannot be told from the host. So the capture is complete in the sense
that `board.sh` wrote what the bridge returned for every boot, and the run is not disturbed by it — but
there is nothing in it. What follows for every session so far:

- `imx8mp-console-scan.py` sees 0 boot banners and 0 rows in every capture (at most 1 line: the time stamp
  of the NUL), so **GPU recoveries are not observable**: `recoveries 0` is not shown for any row, and the
  zero-recovery rule of the session rules cannot be *proved* from a scan yet. A slice reports that as
  found (both slices' READMEs do), and rests the row's health on `rc=0 verdict=done`, `resets=absent`, a
  complete record and `meta.txt`'s boot-boundary checks (`uptime` below the time since the reboot).
- No board time comes from the scan. The per-row times are `back_after` and `uptime`, from `meta.txt`
  (`t_reboot`, `t_back`, `up`).
- Statuses other than Fail (`NotSupported`, `other`) have no names at all: the record carries counts, so
  `merge.py --notpass` lists them as unresolved. The failing names come from the CRC pages, at one rerun of
  the whole entry per six names.
- `tools/cts/deqp-uart-tally.py`, `done_lossy`, and the "names from a console instead of CRC paging" route
  above are unusable on this board until the console delivers bytes. Until then: `NAMES=0` for the rows,
  then the pages, and `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`.

### Expected verdict lines

What the board printed, quoted verbatim from the READMEs of the two `rows01-13` slices (the first boot, entry 0, of each).
Verdin i.MX8MP, `tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows01-13` (commit `9bc82915`, boot `uboot-mmc`):

```
board.sh imx8mp e00 rc=0 verdict=done boot=uboot-mmc row boot_verdict=cycled result=record:DEQP resets=absent record=594b0814,0000012a,00000000,ffff012a back_after=51s uptime=25s
```

Armadillo-X2, `tools/cts/log/2026-11-imx8mp-gles3-x2-05769bf2-rows01-13` (commit `05769bf2`, measured on the Armadillo-X2,
boot `kexec-dev`, so the line says `DEV` and never `row`, and the record has three words):

```
board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent record=594b0814,0000012a,00000000 back_after=40s containers_stopped=<container> (kexec-dev: a development run, never a row)
```

All 13 entries of each slice (e00 .. e12) print this shape with `rc=0 verdict=done resets=absent`; each README quotes
its rows verbatim, and the `9bc82915` slice keeps the page boots in `verdicts.txt`. A name page prints the same line with
`e09-p1` where the row has `e09`, the page selector (`0x8009` here), `result=record:DEQP_FAILS` and a w0 of kind `0a`.
What the X2 does differently (the `DEV` boot, three record words, watchdog ends, `back_after` times) is in
`docs/notes/x2-gc7000ul-board-differences.md`; it is not repeated here.

A DEQP record carries no pass/fail of its own (`status=n/a`), so `verdict=done` means the boot completed
and left a record. It is also `done` for a row with failing cases, so judge a row by its tally, not by this
word. A healthy boot has `boot_verdict=cycled` and `rc=0`. Other outcomes:

| line | meaning |
|---|---|
| `verdict=no_record` | the boot came back without a DEQP record (the image died before its first case) |
| `back_after` near 600 s plus boot, and w3's low half below the entry's mustpass count | a watchdog end: split that entry |
| `rc=5` | the board did not come back, and the chain stops |

## 4. Tally

The `tree` command ends with the tally. To rerun it at any time:

```sh
tools/board.sh imx8mp tally records/imx8mp/es3-$HEAD8
```

It writes `results.tsv` (index, filter, begun, passed, failed, notsup, other, noresult, failing names) and
`rows.md` in the tree directory, prints `e<i>: begun .. pass .. fail .. ns .. other .. no-result ..` for
each row, and ends with:

```
TALLY (133 entries): begun <N> passed <P> failed <F> notsup <S> other <O> noresult <R>
```

How to read it:
- Compare with the AM62P whole tree (RESULTS.md, "ES 3.0: dEQP-GLES3": 36,552 pass / 2,880 fail / 2,195
  NotSupported / 185 QualityWarning / 998 without a result, on `ad2b5ed`). The 48 recorded i.MX8MP entries
  cover 28,459 mustpass cases and read **27,201 pass / 1,851 fail / 530 NotSupported / 12 other / 123
  without a result** (begun 29,594, which counts the cases the wildcards also select).
- A row's `begun` should be at least its mustpass count (from the checker's per-entry lines), and it can
  be higher because of non-mustpass cases the wildcards also select. A lower `begun` means the row ended
  early. Measured: a low `begun` is not by itself a watchdog end — e26 began 500 of its 623 in 338 s, with
  `verdict=done` and a full record, and its rerun gave the same record (its slice README). Compare
  `back_after` with the window before calling it a watchdog end.
- The target for the first run is a complete record for every one of the 133 rows: 48 have one, 85 do not.
  Zero failures is the plan's goal, not this run's.
- To compare two trees, add `TREE_PREV=records/imx8mp/<earlier>` to the `tree` command, or run
  `tools/board.sh imx8mp diff <a> <b>`.

## Before a session: boot route check

All of this is read-only. From 2026-11-16 the board was held for an owner demo and kept on a fast-boot image in
eMMC boot1 (`PARTITION_CONFIG` 0x50, boot partition 2, where the stock Toradex setup boots from boot0). A session
after such a hold first confirms that the board still takes the route `board.sh`'s `uboot-mmc` path expects: the
U-Boot of `docs/notes/imx8mp-netboot.md` reads its environment from boot0 (`bootcmd` = `run yako_hook; run
cm_boot; run distro_bootcmd`, `yako_bootcmd_prev` = `run cm_boot; run distro_bootcmd`), the distro boot finds
Torizon on eMMC partition 1 (U-Boot's `mmc 2:1`, Linux's `mmcblk2p1`), and the staged image lives in
`/boot/yakogl` on that partition (`/boot` is on it too). `BOARD_HOST` and `BOARD_BOOT=uboot-mmc` are set, `BOARD_UART` is not.

```sh
tools/board.sh imx8mp status        # BOARD_BOOT=uboot-mmc
```

`status` runs, on the board: `cat /var/tmp/yakogl-board.lease`; `sudo -n fw_printenv bootcmd bootdelay yako_hook
yako_dflt yako_net yako_mmc yako_addr yako_src yako_server yako_file yako_once yako_default yako_default_left
yako_bootcmd_prev` and the install check (`install: ok`); `ls -l /boot/yakogl`; `findmnt -n -v -o
SOURCE,TARGET,FSROOT -T /boot`. Besides, these single read-only commands on the board (the `findmnt`, `df` and
`fw_printenv` forms are the ones `board.sh` runs before it stages an image):

```sh
sudo -n fw_printenv ver                         # U-Boot as the record: 2024.07-7.7.0+git... (Toradex BSP 7.7)
findmnt -n -v -o SOURCE,TARGET,FSROOT -T /boot   # source /dev/mmcblk2p1, FSROOT below /ostree/deploy/torizon/var
df -B1 --output=avail /boot | tail -1     # at least twice the image
ls -l /boot /boot/yakogl                        # the stock /boot files, and no once-*.bin left over
cat /proc/cmdline                               # the stock Torizon command line (tdxargs with crashkernel=)
cat /sys/kernel/kexec_loaded /sys/kernel/kexec_crash_loaded   # both 0
sudo -n fw_printenv -n yako_once; sudo -n fw_printenv -n yako_default   # both print nothing
```

If the `mmc-utils` package is on the board, `sudo -n mmc extcsd read /dev/mmcblk2` reads `PARTITION_CONFIG`
(`0x08` is boot0; `0x50` is the fast-boot image's boot1). That command is not in `board.sh`; it reads the
register and writes nothing. The check passes only when all of these hold: `ver`, `bootcmd` and
`yako_bootcmd_prev` are as the record of `docs/notes/imx8mp-netboot.md` (with `install: ok` and every other
`yako_*` variable empty), `/var/yakogl` is on `mmcblk2p1`, `/boot` holds the stock Torizon files the record
lists, and no one-shot or default is pending. Any difference (another U-Boot, a `bootcmd` not as recorded,
`/var/yakogl` elsewhere, a `PARTITION_CONFIG` that is not the stock one, files in `/boot` the record does not
know) **stops the session**: nothing is staged, nothing is run, and the report says that a person must restore
the route. Do not repair it from the session.

Never, in any step of a session:
- write the eMMC by hand (the one write `board.sh` makes is the staged image and `yako_once` under its own
  checks; no `dd`, `mmc`, `fw_setenv` or `force_ro` write of boot0 or boot1, no `PARTITION_CONFIG` change);
- write the microSD partitions `fsbla1`, `fsbla2`, `metadata1`, `metadata2`, `fip-a` or `fip-b`;
- repartition any disk;
- load or unload kernel modules (`modprobe`, `insmod`, `rmmod`).

## Running a GLES3 slice session

One ordered procedure for a board session that runs a row range of the 133-entry table and commits it as a
slice. Every command below exists in the tree with the flags shown, and the output described is what its script
prints (read from the script). Steps 1-13 have been run three times on the board, from the one commit
`9bc82915` (the campaign's commit, step 1), as `2026-11-imx8mp-gles3-9bc82915-rows01-13`, `-rows17-34` and `-rows35-51`: what the board
prints is what those runs recorded. The open board-side unknown is the console's **content** (the bridge
delivered no text in all three sessions, nor in the probe of 2026-11-15), not the verdict lines, the records or the tallies.

### Why the 9bc82915 campaign is finished and not restarted

Decision (plan #410, item 1; it reverses the earlier plan to run all 133 entries again at `05769bf2`): finish
the campaign at `9bc82915`. Only entries 13-15 and 51-132 run (on the Armadillo-X2); entries 0-12, 16-33 and 34-50
stay as the Verdin recorded them. The reasons:

- Acceptance requires every slice to name one commit that is on `origin/main`, and
  `imx8mp-gles3-merge.py --check` exits 1 when the inputs name different commits (`different commits: ...`).
  A restart at another commit therefore cannot reuse a recorded slice: it would throw away the 28,459 cases
  (entries 0-12, 16-33 and 34-50) recorded on the Verdin, which cannot be measured again there (the board is off
  the farm). Finishing at `9bc82915` keeps them and costs the 14,351 cases that never ran.
- The board image comes from an `origin/main` commit, and `9bc82915` is one (the three Verdin slices were built
  from it).
- The Verdin and the X2 are the same SoC and GPU, and `merge.py --check` accepts one commit recorded on both
  boards (it names each slice's board). The merged tree says which entries each board measured.
- The `05769bf2` restart was built on the host only (section 2); it ran nothing on a board in this campaign. It
  is not part of it and its figures stay labelled `05769bf2`.

The cost: a current main has more ES 3.0 work than `9bc82915`, so the campaign's figures describe `9bc82915`, not
the tip. A second campaign at a current main is a separate piece of work (an issue), not a reason to hold this one.

### The eleven slices

One session each (only one session holds the board at a time), each
`tools/cts/log/2026-11-imx8mp-gles3-9bc82915-<rows>`; `rowsN-M` is tree entries N-1 to M-1, and
`imx8mp-gles3-slice.py` takes it as `--rows N-M` (with `--commit HASH40 --date YYYY-MM-DD --lines FILE`).
Case counts are the mustpass cases of `tools/cts/imx8mp-gles3-tree.txt`'s entries (the sum is 42,810).

| Run | Slice directory suffix | Entries | Mustpass cases | Largest entry (planner) |
| --- | --- | --- | --- | --- |
| 1 | `rows01-13` | 0-12 | 5,291 | 104 s |
| 2 | `rows14-16` | 13-15 | 1,183 | 80 s |
| 3 | `rows58-67` | 57-66 | 287 | 440 s (entry 59) |
| 4 | `rows52-57` | 51-56 | 2,019 | 280 s |
| 5 | `rows96-107` | 95-106 | 1,461 | 296 s |
| 6 | `rows123-133` | 122-132 | 5,557 | 298 s |
| 7 | `rows68-83` | 67-82 | 670 | 300 s |
| 8 | `rows84-95` | 83-94 | 852 | 300 s |
| 9 | `rows108-122` | 107-121 | 2,322 | 288 s |
| 10 | `rows17-34` | 16-33 | 10,873 | 139 s |
| 11 | `rows35-51` | 34-50 | 12,295 | 138 s |
| | all eleven | 133 | 42,810 | |

The run column is the order below (the slices are named by rows, not by run). Largest-entry figures come from
`imx8mp-gles3-sessions.py`, whose rates for the entries 0-50 are now the `9bc82915` board rates and for the rest
Pi 4 or assumed rates; they are estimates, not measurements at `9bc82915`. No entry is above the
planner's 480 s risk flag (0.8 x the 600 s window); the largest is entry 59 at 440 s.

Order and reasons:
- **Run 1, `rows01-13`, first:** the entries the `9bc82915` campaign already knows best; it proves the image,
  the slice commit and the route, and shows what the 145+ commits changed.
- **Run 2, `rows14-16`:** the shortest slice (blend `fbo_srgb`). Expected (host prediction at `9bc82915`): no
  hang, abort or refusal; nearly all cases Fail by image compare (the sRGB bit written with its mask bit set).
- **Run 3, `rows58-67`** (3d and 2d_array filtering): their per-case rate (22-25 s) is assumed from the AM62P,
  not measured, and these entries are nearest the risk flag; they go early so a watchdog end shows while the rest
  of the plan can still change. Run entry 57 alone first, then entries 58-66 split, because 58-66 may end in a
  WDOG1 reset. Expected (host prediction at `9bc82915`): no GPU hang; only entries 58-66 (rows59-67) may end in a
  WDOG1 reset, by run time alone, entry 59 the worst case at about 500 s.
- **Run 4, `rows52-57`, entry 54 first** (unmeasured texture entry): its measured time rescales the run-time
  guesses for the other texture entries.
- **Runs 5 and 6, `rows96-107` and `rows123-133`, in small ranges:** the longest and the ubo slices. Run entries
  95 and 122-127 as normal entries: no hang is expected (host prediction at `9bc82915`; advice lines below). If one hangs, the console
  scan names the last case (ubo: compare with `block_read`; entry 95: mip level >= 1 of a `_3d` case).
- **Runs 7-11:** the rest, in the order of the table (`rows68-83`, `rows84-95`, `rows108-122`, then the two
  large shader slices `rows17-34` and `rows35-51`).
- One session holds the board at a time; run the slices one after another, each with `RUN_BOUND=800`.

Run advice for the risk slices (host investigations; none of these entries has run on the board, so each is a
prediction the session confirms or corrects):
- **s58 (entries 57-60, `rows58-61`):** entry 57 (`texture.filtering.2d_array`) is not expected to hang; the
  hang label came from commit `2ac54a26` and nothing in the sources supports it. Run it unchanged and
  exclude no case from s58. Watch entry 59 by its run time (the slowest, about 440-500 s of the 600 s window),
  not for a wedge; a WDOG1 end there is a time overrun, not a GPU hang.
- **s95 (entries 94-106, `rows95-107`):** entry 95 (`texture.specification.basic_teximage3d`) has no expected
  hang. Run s95 unchanged with `RUN_BOUND=800`. If it hangs anyway, that points to native 3D mip addressing; the
  console scan's last case (a mip level >= 1 of a `_3d` case) goes into the issue.
- **s118 (entries 117-121, `rows118-122`, `transform_feedback`):** only the 2 `gc-xfb-varying-packing` cases are
  expected not to pass. Any other `transform_feedback` Fail or no-result case is new: triage it as a new cause.
- **s123 (entries 122-127, `rows123-128`, `ubo`):** run as normal entries, about 255 s an entry planned; no hang
  is expected. Expected: Pass for nearly all 2,355 cases (122: 432, 123: 323, 124: 586, 125: 363, 126: 411,
  127: 240) if the constant-offset `load` of `block_read` works on the silicon, which no board run has shown.
  Wrong pictures in every entry at once point to that `load` or its 16-byte alignment (`packed`/`shared` scalars
  in 124-125 decide it); a Fail only in `row_major` or only in `column_major` cases of 127 points to the read lane;
  entry 126's four former link refusals (`single_nested_struct_array` `*_instance_array_both`) are the cheapest
  first check. The `state_query.integers64` and `implementation_limits` ubo-size cases outside this slice stay
  Fail at `9bc82915` (limits reported as 6144 and 1536).
- **Swizzle and 3D wrap-R Fail cases** in any slice at `9bc82915` are expected: their fix `840ea7ec` is later.


Stop rule: a row that ends `board.sh` rc 5 (`the board did not come back`) stops the chain. Stop the session
and report; start no further slice.

Not predictable with the current `imx8mp-gles3-sessions.py`: page counts, and the ES 2.0 time (it has no
`--rows` filter and no GLES2 mustpass option).

Reproduce the table (case counts and the largest entry's estimate, per range):

```
python3 -I tools/cts/imx8mp-gles3-sessions.py | python3 -I -c '
import sys
rows=[l.rstrip("\n").split("\t") for l in sys.stdin if l[:1].isdigit()]
for a,b in [(1,13),(14,16),(17,34),(35,51),(52,57),(58,67),(68,83),(84,95),(96,107),(108,122),(123,133)]:
    s=rows[a-1:b]; t=sum(float(r[2]) for r in s)+60*len(s)
    print("rows%d-%d" % (a,b), len(s), sum(int(r[1]) for r in s), round(t), round(t/3600,2), max(float(r[2]) for r in s))'
```

Columns printed: slice, entries, cases, planned seconds, hours, largest entry's estimate in seconds.

Rules that hold for every step:
- **One commit.** All slices of a campaign come from the same `origin/main` commit, and the image is named after
  it (`es3-<hash8>`). `tools/cts/imx8mp-gles3-merge.py --check` fails when two slices name different commits.
  Check the commit before each slice (steps 1 and 7).
- **One GL client on the board at a time.** `board.sh` takes the board lock and the board lease
  (`/var/tmp/yakogl-board.lease` on the board, waited for up to `LOCK_WAIT`) and refuses (rc 3, retried 60 times,
  30 s apart on the imx8mp) when another session, a console or GPU client or a pending one-shot exists. Start no
  second session, no Linux GL program and no second console reader on the board or its bridge meanwhile.
- **Never brick the board.** Every image arms WDOG1 (`gc_wdog_arm: armed`; `board.sh` refuses an image without
  that marker) and feeds it for a bounded time, 600 s (`CONFIG_GC_BOARD_WDOG_SECONDS=600`), then the SoC resets.
  Run only the table image, through `tree`. Do not use `board.sh imx8mp default ... forever`, `kexec-dev` or
  hand-written U-Boot commands. A row that ends rc 5 (`the board did not come back`) stops the chain: stop the
  session and report; do not keep booting.
- **Zero resets.** A slice counts only when every row is `verdict=done` with `resets=absent` or `0` and the
  console scan shows `recoveries 0` for it. `board.sh` does not count GPU recoveries on this board (its
  `resets=` stays `absent`), so the scan (step 10) is the only recovery check. A row with recoveries is recorded
  as it is and rerun; it is not a clean row. Measured: the scan has shown `recoveries 0` for no row, because it
  has had nothing to read (see "What the three sessions measured"). All three slices are recorded with that
  proof missing, and say so in their READMEs. Do not write `recoveries 0` from a capture without `deqp:` lines:
  until the console delivers bytes, what a clean row rests on is `rc=0 verdict=done`, `resets=absent`, a complete
  record with counts that fit the entry, and `meta.txt`'s boot boundaries (`uptime` below the time since the
  reboot, the board's uptime matching the last return).
- **`RUN_BOUND=800` on every `tree` command (Verdin `uboot-mmc` route only).** On the Verdin imx8mp, `board.sh` defaults to `RUN_BOUND=600`
  (`tools/board.sh`, the non-AM62P branch of the run: `RUN_BOUND=${RUN_BOUND:-600}`), which is the WDOG1 window
  itself, and it counts the bound from the reboot to the first ssh answer of a new boot (`el -gt RUN_BOUND` →
  rc 5). A row that ends by the watchdog comes back after 600 s plus the Linux boot, so with the default it
  would be judged rc 5 (`the board did not come back`, the chain stops) instead of a watchdog end that step 11
  can read. 800 is the AM62P dEQP rule (600 + 60 + boot). All three slices ran with it; no row came near
  either bound (longest `back_after` 338 s, e26).
  **Not on the Armadillo-X2.** `board.sh x2` (`kexec-dev`) does not read `RUN_BOUND`: it waits at most 1500 s
  for Linux after each jump (the literal in `kexec_wait_back`), whatever `RUN_BOUND` says; only the AM62P path
  reads it. On x2 leave it unset. Its board lease is still on the eMMC (`/var/tmp`) and moves to `/tmp` once
  x2-runfix lands.
- **A dark console is "recoveries not observed", never `recoveries 0`.** The three slices ran with
  `BOARD_UART` set and the console delivered only NUL bytes (`\x00`, one per board reset) in every capture.
  The remaining sessions therefore run with `BOARD_UART` **unset** (step 2): `board.sh` then captures nothing
  and step 10's scan has no input. The README says for every row of such a slice that GPU recoveries were not
  observable, as the three READMEs do; a capture of NULs, an empty capture and no capture all mean
  the same and none of them is 0 recoveries.
- **A failure-name page costs a full boot.** Each `e<NN>-p<k>` page reruns the whole entry before it records
  six CRCs (`main.cpp` masks the selector `& 0xff`). Measured from `back_after` in the three `verdicts.txt`
  files (each distinct line counted once; a line can repeat in these files): 157 pages, mean
  **91.8 s** a page (median 70 s, 44-299 s; 73.5 s over rows01-13's 76, 112.1 s over rows17-34's 74, 75.1 s
  over rows35-51's 7), on average 1.0 s more than the row's own `back_after`; 14,405 s (4.0 h) in all,
  against 4,287 s for the 48 rows themselves. Budget a row at its own time once more per page: one page per
  six fails (pages run until six per page cover the fail count in the page's w0), at least one when the row
  has a fail, another status or a case without a result, and at most 40 (`name_pages` in `tools/board.sh`).
- **Board times.** Record each row's time: `back_after=<n>s` of its verdict line and the scan's elapsed time.
- **Before the first slice of a session, the boot route check** (previous section, read-only). After a hold of
  the board it comes before step 9 and before anything is staged.
- **No addresses in files.** `BOARD_HOST` and `BOARD_UART` come from the environment only. Name them in a
  README, never their values. Before committing, read every file for `@` logins, dotted-quad numbers, `:port`
  and `/dev/`.

1. **Fix the commit.**
   ```sh
   git fetch origin
   COMMIT=$(git rev-parse origin/main); HEAD8=${COMMIT:0:8}
   git rev-parse HEAD         # must equal $COMMIT when you build: the image is built from this checkout
   ```
   The first slice sets `COMMIT` for the campaign. Later sessions use the same value even if `origin/main` has
   moved (pass it as `--commit` in step 7). A new campaign is needed only when the table or the image code
   changed. If `git fetch` fails, say so; do not take a stale ref for the current one.

   **The slices of this campaign** do not take `origin/main`: they fix the campaign commit and split the two roles. The image is built at the campaign commit (steps 3-4 in a
   worktree of it); every script (`board.sh`, the wrapper, preflight, merge, slice) runs from the integration
   tip's checkout, against the same `$IMX8MP_OUT`. That is what the three `9bc82915` slices did (their READMEs: "the
   image is the campaign commit's, the runner the current one").
   ```sh
   COMMIT=9bc82915e06367b46e3a62b644dbf2bb659d72ad; HEAD8=9bc82915
   git worktree add --detach ../yakogl-9bc82915 "$COMMIT"     # build steps 3-4 from here
   ```
   Before the session, run the host selftests of the merge and the record pipeline from the integration
   tip with `bash` (both files are not executable, so `./` does not run them; `cts-selftest.sh` calls every
   selftest as `bash <file>` too):
   ```sh
   TMPDIR=<dir> bash tools/cts/imx8mp-gles3-merge-selftest.sh
   TMPDIR=<dir> bash tools/cts/imx8mp-gles3-pipeline-selftest.sh
   ```
   Both refuse to run without `TMPDIR` and write nothing outside it; exit 0 when the chain agrees.

2. **Environment** (names only; the values come from the shell environment): `IMX8MP_OUT`, `DEQP_STAGE1`
   (the gles3 stage 1 directory; `$IMX8MP_OUT/deqp-stage1-gles3` is the default of the `gles3` arguments),
   `ZEPHYR_WS`, `ZEPHYR_VENV`, `ZEPHYR_SDK_INSTALL_DIR`, `HAL_NXP_DIR`, `BOARD_HOST` and `BOARD_BOOT=uboot-mmc`.
   `BOARD_UART` stays **unset** unless a person has confirmed that the console delivers text. `DEQP_STAGE1` has to name the **gles3** stage 1 in the shell too: `imx8mp-deqp-build.sh
   --gles3` and `imx8mp-deqp-stage1.sh gles3` set what they build from (`$DEQP_STAGE1_GLES3`, default
   `$IMX8MP_OUT/deqp-stage1-gles3`), but the preflight (step 7) and step 3 read `DEQP_STAGE1` and look in it
   for `build/modules/gles3/libdeqp-gles3-package.a` — with `DEQP_STAGE1` naming a gles2 stage 1 the preflight
   prints `FAIL stage 1 package missing (<DEQP_STAGE1>/build/modules/gles3/libdeqp-gles3-package.a)` and every
   other line stays ok, which reads like a broken image rather than a wrong variable. `tools/cts/imx8mp-env.sh` is sourced by the build scripts, not run. It needs `ZEPHYR_WS` (the
   old `ZEPHYR_WORKSPACE` is still read), `ZEPHYR_VENV`, `ZEPHYR_SDK_INSTALL_DIR` and `IMX8MP_OUT`, creates
   `$IMX8MP_OUT`, and exits 2 with `imx8mp: <NAME> is not set` (or `... not found`) when one is missing.

3. **Stage 1** (skip it when `$DEQP_STAGE1/build/modules/gles3/libdeqp-gles3-package.a` exists for the pinned
   VK-GL-CTS revision; section 1 has the checkout):
   ```sh
   tools/cts/imx8mp-deqp-stage1.sh gles3
   ```
   Prints `rc=<n>` and the last 5 log lines (log: `$IMX8MP_OUT/deqp-stage1.log`); on a failure it also prints the
   first `FAILED:` block. The exit status is the build's (2 for a bad `DEQP_MODULE`). Expected: `rc=0`.

4. **Table image**, console on (the fragment does no harm with `BOARD_UART` unset and a later session with a
   working console needs it; the SNVS record is unchanged by it):
   ```sh
   IMX8MP_CONSOLE=1 tools/cts/imx8mp-deqp-build.sh --gles3 es3-$HEAD8 'dEQP-GLES3.info.*' \
       --table tools/cts/imx8mp-gles3-tree.txt
   ```
   Only the value `1` of `IMX8MP_CONSOLE` adds the console fragment; without it the image is silent and steps
   10 and 11 have no console to read. Build one kind of image per campaign under the one name. Expected output:
   `imx8mp: 133 table rows -> <out>/es3-<hash8>.table.conf`, `rc=0`, then
   `check-deqp-images: the dEQP image recipes build what conformance needs`. A `check-deqp-images: FAIL ...`
   line followed by `imx8mp: warning: not a conformance image` means the image would not report ES 3.0. The
   exit status is the build's; a usage error exits 2. The log is `$IMX8MP_OUT/es3-$HEAD8.log`. Check that the
   console took:
   `grep -E '^CONFIG_(UART_CONSOLE|PRINTK|STDOUT_CONSOLE)=y' $IMX8MP_OUT/es3-$HEAD8/zephyr/.config` should print
   three lines (measured: each of the three builds printed all three; if one is missing, stop and report). The
   build also stamps itself (`driver/samples/zephyr/common/sample.cmake`): the configure log prints `pvr
   sample build: tree <git describe --always --dirty of the build checkout> table <sha256 prefix of
   tests/reference/blobs.rs>` — the three slices read `tree 9bc82915 table 6c5b8a70`, zephyr
   `af17c0c8aa2a`. `tree` is the campaign commit (its `dirty` suffix is how a build of a worktree with an
   uncommitted `blobs.rs` shows itself); `table` is the **shader** table's hash, not the case table's. The
   image prints it on the console before its first case (`sample_glue.c`); the dry run's per-row line carries it
   (`build <tree>`) and each run's `meta.txt` records it as `image_build=`. The `dirty` suffix works: a dry run
   of an image built in a checkout with uncommitted edits read `build e6e68ff7-dirty`.

5. **Artefacts for the session note:**
   ```sh
   tools/cts/imx8mp-gles3-artefacts.sh es3-$HEAD8
   ```
   Prints `<bytes> <sha256> <path>` for `zephyr.bin`, `zephyr.elf`, `es3-$HEAD8.table.conf`,
   `libdeqp-gles3-package.a` and `libdeqp-gles3-functional.a`, then the two `.config` lines for
   `CONFIG_DEQP_REPORT_ES2` and `CONFIG_YAKOGL_REPORT_ES2` (`# ... is not set` expected; `... not in .config` if
   absent) and the linker's `Memory region`/`RAM:` lines. It exits non-zero when a file is missing. These lines
   go into the slice README. Measured across the three slices and a fourth build at `e6e68ff7`: the stage 1
   shas are the same on every host and on every commit that keeps the VK-GL-CTS pin (`2fff5184…`, `7b842c95…`);
   `zephyr.bin` and `es3-<hash8>.table.conf` are byte-identical across hosts for one commit; `zephyr.elf` is not
   (its debug paths), so a README quotes the elf sha of its own build. `imx8mp-gles3-artefacts.sh` matches the
   linker's indented `Memory region`/`RAM:`/`FLASH:` rows (the linker right-aligns the region names; earlier
   versions anchored the grep at the line start and printed the header with no `RAM:` row, seen in slice
   rows17-34). The dry run's `footprint <bytes>` line is the fallback when the build log is absent. That fix
   (`aaaaab0f`) is **not in the campaign commit `9bc82915`**: a worktree of it runs the
   old script, which printed the header and no `RAM:` row for the `9bc82915` image. Run the integration tip's
   script (step 1) against the same `$IMX8MP_OUT` (it reads only the build's files; measured: the same five lines, then `FLASH:` and
   `RAM: 233860 KB 256 MB 89.21%`), or quote the `RAM:` row of `$IMX8MP_OUT/es3-$HEAD8.log`.

6. **Plan the slices** (host only):
   ```sh
   python3 -I tools/cts/imx8mp-gles3-sessions.py --sessions 6 --overhead 60     # or --session-budget <seconds>
   python3 -I tools/cts/imx8mp-gles3-sessions.py | awk -F'\t' '$5=="RISK"'      # entries near the window
   ```
   With neither option it prints a `#` header (every rate and its source) and one row per entry: `index cases
   est_seconds rate_source risk first_pattern`. With `--sessions N` or `--session-budget S` it prints `session
   start end entries cases est_seconds risky_entries`: contiguous inclusive ranges of entries counted from 0,
   which is what `TREE_ROWS` takes. `risk` is `RISK` when the estimate passes 0.8 x 600 s (`--margin`,
   `--window`, `--scale` change it). The rates are the Pi 4 record's where measured and otherwise assumed from
   the table header; the GC7000UL/V3D ratio is unmeasured, so the figures order the work, they are not limits.
   Exit 1 with `WARNING:` on stderr when the table and the mustpass list disagree. Expected (host prediction at
   `9bc82915`; the slices will confirm): no hang, abort or refusal on entries 13-15 (nearly all of the ~1,150
   `fbo_srgb` cases Fail by image compare: `pe_logic_op_srgb`, `src/vivante/backend.rs:718-728`, writes the sRGB
   bit with its mask bit set), 51 (`shaders.uniform_block`: 118/118 Pass; a NoResult there most likely means
   `texture_functions` hung earlier in the same entry), 57, 95, 117-121 (`transform_feedback`), 122-127 (`ubo`)
   and 131-132 (`vertex_array_objects`, `vertex_arrays`); run them as normal entries. Nothing in `src/vivante`,
   `driver` or `src/gl` points to a GPU hang in `texture.filtering.2d_array` and `3d` (entries 57-66); only
   entries 58-66 may end in a WDOG1 (600 s) reset, by run time alone, entry 59 the worst case at about 500 s
   (an estimate that assumes 22-25 s per `filtering.3d` case). Entries 58-60 contain no mipmap filter. If entry
   95 or one of 122-127 hangs anyway, the console scan names the last case: for `ubo` compare it first with
   `block_read`, for entry 95 with mip level >= 1 of a `_3d` case. Run entry 54 (an unmeasured texture entry)
   early in its slice: its measured time rescales the run-time guesses for the other texture entries. Measured, none of the 48 recorded entries hung or ran out its window,
   and the estimates were high rather than low for them (`rows35-51` ran 45-105 s an entry where the planner
   said 106-298 s). None of the RISK-flagged entries has run, so those expectations are still open (`TREE_ROWS=13-15` is the
   nearest unrun one: 450 + 250 + 483 = 1,183 mustpass cases, the rest of `fragment_ops.blend.fbo_srgb`).

7. **Preflight** (read-only; no network, no board):
   ```sh
   tools/cts/imx8mp-gles3-preflight.sh --commit "$COMMIT" --out "$IMX8MP_OUT"      # also: --table <file>
   ```
   One line per check, `  ok   <text>` or `  FAIL <text>`: `IMX8MP_OUT`, `DEQP_STAGE1`, `ZEPHYR_WS` and
   `HAL_NXP_DIR` set and existing, `BOARD_UART is set` (with `BOARD_UART` unset it prints `FAIL BOARD_UART is
   unset` and ends `preflight: 1 check(s) FAILED`: expected in a session without a console, every other line must
   be `ok`), the stage 1 package, `table passes
   check-imx8mp-gles3-tree.py`, `table image exists (es3-<hash8> ...)`, `image es3-<hash8> is commit <hash8>`.
   The last line is `preflight: all ok` (exit 0) or `preflight: <n> check(s) FAILED` (exit 1); a bad option exits
   2. `--commit` defaults to `git rev-parse origin/main`, so pass the campaign commit once main has moved. Run
   it before every slice. Run against the real build three times it printed nine `ok` lines and
   `preflight: all ok` (its selftest covers stub files only). At `9bc82915`, with `BOARD_UART` unset: eight `ok`
   lines (`table image exists (es3-9bc82915)`, `image es3-9bc82915 is commit 9bc82915`), `FAIL BOARD_UART is
   unset` and `preflight: 1 check(s) FAILED`, the expected shape of a session without a console. `DEQP_STAGE1` must name the gles3 stage 1 (step
   2): the `stage 1 package` line is the only one that reads the gles3 path, so a gles2 `DEQP_STAGE1` gives two
   `FAIL` lines (`DEQP_STAGE1 is set, directory does not exist` and `stage 1 package missing …`) and seven `ok`,
   which reads like a broken image rather than a wrong variable. In a checkout where `origin/main` does not
   resolve (a detached clone, a partial one) it adds `FAIL no commit: origin/main does not resolve (give
   --commit)`: pass `--commit` explicitly there.

8. **Dry run** the slice (touches no board):
   ```sh
   TREE_ROWS=0-9 TREE_IMAGE=$IMX8MP_OUT/es3-$HEAD8/zephyr/zephyr.bin \
     tools/cts/imx8mp-gles3-board.sh --dry-run tree records/imx8mp/es3-$HEAD8-rows01-10
   ```
   Prints the `DRY host$ ...` steps for each selected row (`e00`, ..., selector = entry index) and checks the
   image on the host. `TREE_ROWS` counts entries from 0, inclusive (`0-9`, `57,60-66`). Always set `TREE_IMAGE`:
   without it the wrapper takes the newest `$IMX8MP_OUT/es3-*/zephyr/zephyr.bin` by modification time, which can be
   another commit's image. The wrapper only fills in the image and `tools/cts/imx8mp-gles3-tree.txt`; its one
   option is `--dry-run`, its verbs are `tree` and `tally`, and anything else exits 2.

9. **Board state** (after the boot route check; reads the board; `BOARD_HOST` and `BOARD_BOOT=uboot-mmc` set):
   ```sh
   tools/board.sh imx8mp status
   ```
   Shows the lease (`none` expected), the board clock and the eMMC staging area. A foreign lease or session
   means stop. If the real run is refused because the U-Boot hook is not installed, `tools/board.sh imx8mp
   install` is the one-time fix, by whoever owns the board; do not improvise.

10. **Run the slice, then scan the console** (the scan only when `BOARD_UART` was set; without it there is
    no console file and the SNVS record is what the verdicts rest on).
    ```sh
    OUT=records/imx8mp/es3-$HEAD8-rows01-10
    # BOARD_UART unset (add BOARD_UART=<local feed bridge> only once a person has confirmed the console delivers text)
    TREE_ROWS=0-9 TREE_IMAGE=$IMX8MP_OUT/es3-$HEAD8/zephyr/zephyr.bin BOARD_BOOT=uboot-mmc \
      BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=800 \
      NAMES=0 tools/cts/imx8mp-gles3-board.sh tree "$OUT" 2>&1 | tee "$OUT.log"      # pass 1: the rows
    TREE_ROWS=0-9 TREE_IMAGE=$IMX8MP_OUT/es3-$HEAD8/zephyr/zephyr.bin BOARD_BOOT=uboot-mmc \
      BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt RUN_BOUND=800 \
      tools/cts/imx8mp-gles3-board.sh tree "$OUT" 2>&1 | tee -a "$OUT.log"           # pass 2: the name pages
    ```
    The two passes are what the three slices did: `NAMES=0` keeps the pages out of the first pass (a page is a
    full rerun of its entry), then the same command without `NAMES` runs the pages for the rows that have
    failures or other statuses. Rows whose fails exceed 40 pages can be left for a later session (see "How
    records are read"). A long pass 2 can be split by `TREE_ROWS` (slice `rows17-34` ran it as three passes:
    `16-33`, then `23,24,27`, then `27`); stop a pass **before** arming the next boot, then `board.sh imx8mp
    status` and clear the unfinished run directory (it holds only `meta.txt` and an empty capture, no
    `INDEX.txt`) out of `$OUT` before the next pass.
    Wait for `TREE-EXIT`. Per row it prints the three lines of "Expected verdict lines" (`=== e00 ...`,
    `board.sh imx8mp e00 rc=0 verdict=done ... resets=absent record=594b08xx,... back_after=<n>s uptime=<n>s`,
    `=== e00 rc=0 ...`). A row with failures, other statuses or cases without a result then boots again as
    `e00-p0`, ... unless `NAMES=0`. At the end come the tally (`TALLY (133 entries): ...`; it counts every
    table line, and the rows not run show `-`) and `TREE-EXIT`. A row's run directory
    `$OUT/<YYYYMMDD-HHMM>-e00-<sha8>/` holds `meta.txt`, `INDEX.txt`, `snvs.txt` and, with `BOARD_UART` set,
    `console.raw`, `console.ts` and `console.txt`. `tree` goes on after a row that is not `done` (rc 4 for that
    row) and stops at rc 5. Running the same command again skips every row that has an `INDEX.txt`: to redo a
    row, move its run directories (`e<NN>` and `e<NN>-p<page>`) out of `$OUT` first and say so in the README.
    Scan the capture:
    ```sh
    python3 -I tools/cts/imx8mp-console-scan.py --watch 58-66 \
      $(ls -d "$OUT"/*/ | grep -v -e '-p[0-9]\+-[0-9a-f]\{8\}/$')
    ```
    The arguments are files or run directories (a directory means its `console.txt`, else `console.ts`, else
    `console.raw`); `-q` prints only the per-row table; `--one-based` reads `--watch` as table line numbers. It
    prints `== <file> (<n> lines, <b> boot banner(s), <r> row(s))`, the events by kind (`ROW` selector line, `REC`
    GPU recovery, `WDOG` watchdog arming and end and every boot banner, `FAULT`, `END`) and one line per row:
    `row <n> <start> <elapsed> results <n> recoveries <n> finish deqp: summary: ...`. A row that stopped is
    `!! NO FINISH row <n> (hang | watchdog end | reset)` with the last case that printed a result. Exit 0: every
    row finished; 1: a row did not; 2: bad input. A row is clean with a `finish` line, `recoveries 0` and an
    elapsed time well under 600 s. A capture without `deqp:` lines means the image was built without
    `IMX8MP_CONSOLE=1` or the bridge missed the run (**unverified** on this board).

11. **Read the slice's verdicts** (no board):
    ```sh
    tools/cts/imx8mp-gles3-board.sh tally "$OUT" | tee "$OUT.tally.txt"
    ```
    It recomputes every run's verdict line from its files, then writes `results.tsv` and `rows.md` in `$OUT`.
    Every `e<NN>` row of the slice must read `rc=0 verdict=done` and `resets=absent` or `0`. The others:
    `verdict=no_record` (died before the first case), `done_lossy` (the capture dropped result lines: rerun),
    `done_stopped` (dEQP ended the session early, `complete=0`: the cases after the last one never began),
    `done_with_resets`, `died_after=<stage>`, or `back_after` near 600 s plus boot with `begun` below the entry's
    mustpass count (a watchdog end: step 16). Rerun a row that is not clean once; if it repeats, record it as it is
    and treat it in step 16 or the triage. Note each row's `back_after` and scan elapsed time. Measured: all 48
    rows and all 157 page boots read `rc=0 verdict=done` with `resets=absent`; no row read `no_record`,
    `done_lossy`, `done_stopped` or `died_after` on this board. e26 is the shape to know: its record shows the
    shortfall (`begun` 500 of 623 mustpass) while the row still reads `done`, and its rerun (its own directory,
    `NAMES=0`) gave the same record word for word — the shortfall was recorded as it is and sent to the triage,
    not fixed by a split (step 16 does not help when the stop is a property of one case).

12. **Commit the slice** as `tools/cts/log/<YYYY-MM-DD>-imx8mp-gles3-<hash8>-rowsAA-BB/` (`tools/cts/log/README.md`:
    the board clock's day; `rowsAA-BB` counts table lines from 1, so `TREE_ROWS=0-9` is `rows01-10`). Contents:
    - `results.tsv` and `rows.md` from `$OUT`;
    - `README.md`: the **full 40-hex** `origin/main` commit, the step 5 artefact lines, the exact commands with the
      knob names (`TREE_ROWS`, `NAMES`, `IMX8MP_CONSOLE`, `BOARD_BOOT`; never the values of `BOARD_HOST` or
      `BOARD_UART`), the session window, the verdict lines verbatim from step 11 (`board.sh imx8mp e<NN> rc=0
      verdict=done ... resets=...`; merge reads exactly these lines of the README or of an `INDEX.txt` and fails a
      slice without them), per-row `back_after` and scan elapsed time, recoveries per row and the evidence that the
      board did not reboot outside the rows;
    - each row's `console.txt` as `e<NN>.console.txt` (merge reads `*console.txt` at the top and
      `<dir>/console.txt` below it; a committed `.txt` starts with the three `#` lines of
      `tools/cts/log/README.md`) or a `cases.tsv`, and the scan output as `console-scan.txt`.
    `console.raw` and `console.ts` stay out. `board.sh` redacts the copies in `$OUT`; read every file again.

    `tools/cts/imx8mp-gles3-slice.py` drafts the README from the captured `board.sh` stdout: `--commit <40-hex>
    --rows AA-BB --date <YYYY-MM-DD> --lines <stdout> --results $OUT/results.tsv --records <run dirs> --out
    <slice dir>`. It writes the commit line, the verdict lines (one per entry, verbatim, in a fenced block), the
    per-entry table and the not-pass list, and refuses (exit 2) a short hash, an entry of the range without a
    line, two different lines for one entry (pass only the rerun that counts), an entry outside the range, a
    missing run directory and a `results.tsv` without the entry; a draft that `imx8mp-gles3-redact.py --check`
    flags is not written (exit 1). The artefact lines, the commands, the session window and the "Resets and
    reboots outside the rows" and "Console" sections are still added by hand.

    **The slice record layout**, as the three slices on `origin/main` have it
    (`2026-11-imx8mp-gles3-9bc82915-rows01-13`, `-rows17-34`, `-rows35-51`). The name of a slice of this campaign is
    `2026-11-imx8mp-gles3-9bc82915-rowsAA-BB` — the run-day date as `tools/cts/log/README.md`'s rule asks
    (the three earlier slices used `<YYYY-MM>`); the shape (`rowsAA-BB` from 1: entries 51-56 are `rows52-57`). One directory holds:
    - `README.md`: SPDX comment lines, the title `# i.MX8MP dEQP-GLES3 table image es3-9bc82915, rows AA-BB
      (entries A-B)`, a `commit <40-hex>` line, the run window in the board's clock (UTC) and the plan item,
      then the sections `## What ran` (build host and worktree, the step 5 artefact lines, preflight and dry run,
      the exact commands with the knob names, `RUN_BOUND=800` and `NAMES=0` explained), `## Verdict lines` (one
      fenced block, one line per entry, verbatim: what `merge.py` reads), `## Result` (the per-entry table:
      tally, `back_after`, `uptime`, page count; the failing names and any finding as `###` subsections),
      `## Console: what the bridge delivered`, `## Resets and reboots outside the rows` (`meta.txt`: the board's
      uptime at the end against the last boot's `t_back` minus its `uptime`, refusals, retries, lease and
      `yako_once` at the end) and `## Files`;
    - `results.tsv` and `rows.md` from `board.sh tally` (every table entry, `-` for the rows not run), each with
      a REUSE `.license` sidecar (the tool's output carries no header of its own);
    - `verdicts.txt`: three `#` lines (SPDX and what it is), then every `board.sh imx8mp e<NN>` and
      `e<NN>-p<k>` verdict line of the run logs, verbatim (the same line can appear more than once); `merge.py`
      does not read this file;
    - with `BOARD_UART` set only: one `e<NN>.console.txt` per row (three `#` lines, a `# capture: <n> bytes in
      console.raw, <n> line(s) in console.ts` line, then the capture) and `console-scan.txt` (three `#` lines naming the
      command and the run, then the scan over the row directories, pages left out).
    A session with `BOARD_UART` unset (the remaining ones) has no capture, so it commits no `*.console.txt` and
    no `console-scan.txt`; its `## Console` section says the console was not captured and recoveries were not
    observed (rule "A dark console"). No run directory, `console.raw` or `console.ts` is committed: they stay
    under `records/` (gitignored).

    What the campaign tools enforce on a committed slice (read from `merge.py`, `imx8mp-gles3-acceptance.sh`
    and `imx8mp-gles3-redact.py` as they are on `main`; the acceptance script is the campaign's c1-c8 run
    for issue #24, read-only):

    - **Verdict lines, one per entry.** merge reads `board.sh <board> e<NN> rc=<n> verdict=<v> ...
      resets=<r>` lines out of the slice's README (and out of `INDEX`-named files; a `verdicts.txt` is not
      read), taking the last line for each entry. Every entry with a tally needs one; a clean entry reads
      `rc=0`, `verdict=done`, `resets=absent` or `0`, and a README without any such line fails the check
      (`no verdict lines`). Page lines (`e09-p1`) are not verdict-checked. For the ES 2.0 directories the
      acceptance check c6 wants at least 29 `board.sh imx8mp e<N> rc=` lines in their `README.md` files.
    - **The commit.** The 40-hex `origin/main` commit must be in the README: merge takes the first 40-hex
      string there (else a hash following `main` or `commit` in its text, else the 8-40-hex tail of the
      directory name — a `...-rowsAA-BB` slice name does not end in one, so the README has to carry it).
      Two slices agree when the shorter hash is a prefix of the longer, at least 8 characters; a slice with
      no commit anywhere fails with `names no commit`.
    - **results.tsv.** The index column is the table line number and the filter column equals that line. In
      the failing names cell every case is named once: "Failing names" says what merge reads as a collision
      group and what it calls `case listed twice` (a repeated name, a collision group listed more than once
      per candidate, a candidate also named alone, a case named in two entries).
    - **What a dash row means.** `board.sh tally` writes a row for every entry of the table, `-` in every
      count cell for the rows a `TREE_ROWS` slice did not run. merge never reads a dash row as a record: an
      entry whose only row is a dash is a no-record entry (`--check`: it is in the `no record:` line;
      `--notpass`: `NoResult` per mustpass case; `--totals`: zeros), and it claims nothing where another
      slice has a real row for that entry. A `-` in `passed`..`other` is unknown, never a zero. The
      `--check` summary counts only real rows — a placeholder is never one of its "entries with a record"
      (since "cts: merge --check counts only real records", 2026-11-17); the `no record:` line is what
      names the unrun entries.
    - **The acceptance globs.** c1-c3 run merge `--check`, merge `--notpass` (its output must equal
      `docs/es3/imx8mp-gles3-notpass.tsv` without that file's `# SPDX` lines) and the report over
      `tools/cts/log/*-imx8mp-gles3-*-rows*`; c3 takes the campaign day from a `*-imx8mp-gles3-*-rows01-13`
      directory named `<YYYY-MM-DD>-...` (else give `--date`). c5 reads this recipe: it must name
      `rows01-13` and must not carry the script's not-yet-run phrase. c8 scans every text file under
      `tools/cts/log/*-imx8mp-gles3-*` and `tools/cts/log/*-imx8mp-es2-*` for a `/dev/tty(USB|ACM)` path, a
      dotted-quad address (with `:port`), and a `user@…` login (user, `@`, host, dot, domain word) — the
      same three patterns as `imx8mp-gles3-redact.py --check`, which a session runs over its records before
      committing.

13. **Merge check** of one slice, then of all of them:
    ```sh
    python3 -I tools/cts/imx8mp-gles3-merge.py --check --partial tools/cts/log/<slice dir>
    python3 -I tools/cts/imx8mp-gles3-merge.py --check tools/cts/log/*-imx8mp-gles3-<hash8>-rows*
    ```
    Prints `FAIL: <problem>` lines and `checked <n> inputs, <m> entries with a record: OK` (exit 0) or `FAILED`
    (exit 1). It fails on an entry in two slices, different commits, a row that does not fit the table, a case
    listed twice, a slice without verdict lines, an entry whose verdict is not `done` with rc 0 and resets
    absent or 0, and (without `--partial`) entries with no record: `no record: <n> of 133 entries (<span>), <k>
    mustpass cases`. `--table` and `--mustpass` default to the committed files.

    Measured on the three committed slices, rechecked at the time of this edit against merge.py as it is since
    `0dbcf131` (the collision reading of "Failing names") and "cts: merge --check counts only real records":
    `--check --partial` is OK on every slice — `rows01-13` included, printing `checked 1 inputs, 13 entries
    with a record: OK` — and the full `--check` over the three reports only the entries that have not run,
    its summary counting the real rows (13 + 18 + 17 = 48 entries), never the dash placeholders:

    ```
    FAIL: no record: 85 of 133 entries (13-15,51-132), 14351 mustpass cases
    checked 3 inputs, 48 entries with a record: FAILED
    ```

    The `no record` line is what a campaign looks like mid-way and is expected until every entry has run. e9's
    CRC-16 collision ("Failing names") no longer blocks the check: the group listed twice counts as the two
    cases named once each, and the campaign can close with that `results.tsv` as it is. `case listed twice`
    still fires on a real duplicate — a plain name repeated, a collision group listed more than once per
    candidate, a candidate named alone, a case named in two entries — and `rows01-13`'s README (the page
    positions, the 114 names for 114 fails) stays the evidence for reading the collision. Quote the remaining
    `FAIL` lines in the report; do not rewrite `results.tsv` to change what the record says.

14. **Not-pass list, totals, triage and the board-vs-host comparison** (the check of step 13 read as the
    campaign's state: its `no record` line while entries are unrun):
    ```sh
    D=$(ls -d tools/cts/log/*-imx8mp-gles3-<hash8>-rows*)
    python3 -I tools/cts/imx8mp-gles3-merge.py --totals $D
    (printf '# SPDX-License-Identifier: Apache-2.0\n# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.\n'
     python3 -I tools/cts/imx8mp-gles3-merge.py --notpass $D) > docs/es3/imx8mp-gles3-notpass.tsv
    # Neither the triage nor the comparison treats NoResult specially: it rides into their counts as just
    # another outcome. Filter it out first — NoResult rows are written for exactly the entries with no
    # usable record, so this is also the filter to the entries that have one (the '#' header and comment
    # lines may stay; the readers ignore them).
    grep -v ':NoResult ' docs/es3/imx8mp-gles3-notpass.tsv > notpass-run.tsv
    python3 -I tools/cts/gles3-triage.py notpass-run.tsv \
      --host docs/es3/host-gles3-tip.tsv --table tools/cts/imx8mp-gles3-tree.txt > issue-drafts.md
    python3 -I tools/cts/imx8mp-gles3-compare.py notpass-run.tsv \
      docs/es3/host-gc-gles3-5454be1b/host-gc-gles3-notpass.tsv --gpu vivante \
      --causes tools/cts/imx8mp-gles3-causes.tsv --table tools/cts/imx8mp-gles3-tree.txt > board-vs-host.md
    ```
    `--totals` prints a per-entry table (`mustpass begun pass fail n.s. other none`), the `total` row and
    `no record: ...`. `--notpass` prints `#` header lines (commit, entries run) and one `e<i>:<Status> <case>`
    per case that is not Pass: Fail, NotSupported, QualityWarning, CompatibilityWarning, ResourceError,
    InternalError, Crash, Timeout, and `NoResult` for every case of an entry without a usable record. It adds `#
    e<i>: unresolved ...` comments for cases nothing places. Failing names come from `results.tsv`; every other
    status comes from the slice's consoles or `cases.tsv`, so a slice without them lists only the Fails. In
    these two modes the problems that `--check` fails on are warnings on stderr. `gles3-triage.py` writes
    markdown issue drafts to stdout: cases grouped by their path cut at `--depth` (4) levels, with the host
    verdict of the group (`host-also-fails`, `board-only`, `host-mixed`, `host-notsupported`, `host-unknown`;
    `--gpu` defaults to `vivante`, `--examples` is 5) and the table entry `eNN`. Only the host's non-render groups
    are a firm guide. `imx8mp-gles3-compare.py` compares the two not-pass lists per case: `host-predicted`
    (the host lists the case with the same outcome, or both outcomes are fail-like), `host-other` (the host
    lists it with another outcome), `board-only` (the host list lacks the case); cases the host lists and the
    board list does not are counted per cause. `--causes` groups by the first matching glob of the cause map
    (`tools/cts/imx8mp-gles3-causes.tsv`), `--table` names each case's entry, `--tsv` prints one row per
    case. The host list is the committed HOST-ONLY GC7000UL column
    `docs/es3/host-gc-gles3-5454be1b/host-gc-gles3-notpass.tsv` — the one the earlier campaign's table and
    `imx8mp-gles3-finish.sh` compare against — not the three-GPU `docs/es3/host-gles3-notpass.tsv`, and
    `--gpu vivante` names its gpu column (every row of it is vivante) so the warning a gpu column read
    without `--gpu` would print stays off stderr. It does not filter the board list either: it reads
    `NoResult` as an outcome like any other, so
    unfiltered the unrun entries' `NoResult` rows ride into the `board-only` and `host-other` counts on top
    of the board's real cases (the `grep` in the block above is the filter). Agents never run `gh`: the
    drafts go into the report. Keep `issue-drafts.md`, `notpass-run.tsv` and `board-vs-host.md` out of the
    commit; the results item places the final comparison table in `docs/es3/` (the earlier campaign's is
    `docs/es3/imx8mp-gles3-compare-9bc82915.tsv`).

    Two things measured on the campaign (`9bc82915`, three slices):

    - **Filter the not-pass list to the entries that have a record before triaging and before comparing.**
      `--notpass` writes `NoResult` for every case of every entry without one, and `--notpass` over a subset
      of slices still counts the whole 133-entry table: 15,333 rows for the three committed slices, of which
      14,351 are the 85 unrun entries' `NoResult`. Triage and comparison read those rows as verdicts, and
      triaged as it is, that buries the board's own verdicts. The `grep -v ':NoResult '` in the block above
      is the exact filter: `NoResult` rows exist only for entries without a usable record, so it keeps
      exactly the `e<i>:Fail` (and other status) rows whose *i* has a record: 873 named failing cases, 187
      groups.
    - **A slice with no console text names only its Fails.** Measured: of the 1,851 board fails 873 are named; the
      530 NotSupported and 12 other cases have counts only, and 25 CRCs stay unresolved (3 + 18 + 4 in the three
      `results.tsv` files, printed as `# e<i>: unresolved …` comments) because they belong to cases outside the
      row's filter. Naming the NotSupported cases needs a console or a `cases.tsv`, which this board cannot yet
      produce.
    - Against the HOST-ONLY `vivante` column of `docs/es3/host-gles3-tip.tsv`: 263 of the 873 fall in groups where
      the host also fails and never passes (GL core or shader-compiler side), 1 is board-only
      (`functional.lifetime.attach.deleted_output`, e22), the rest read `host-mixed` or `host-unknown` because the
      host table is per two-level group (`functional.fbo`, `functional.shaders`) and those are render groups the
      host cannot judge. `--depth 4` groups are finer than the host rows, so a group with 0 in both host columns
      is the host saying nothing, not the host passing.

15. **Results drafts** (edits no file):
    ```sh
    python3 -I tools/cts/imx8mp-gles3-report.py --date <YYYY-MM-DD> $D
    ```
    Runs `--check` and `--totals` and prints four headed blocks: the RESULTS.md entry, the STATUS.md line
    (Japanese), the ROADMAP stage 4 line and the text of the GitHub status comment. Exit 0 when the check passed;
    exit 1 marks the drafts PARTIAL and names the problems. The drafts go into RESULTS.md, STATUS.md and
    ROADMAP.md only in the final results item, not in a slice commit.

16. **An entry that overruns the window** (a watchdog end: `begun` below the mustpass count, `back_after` near
    600 s plus boot, the scan's `NO FINISH row <n> (watchdog end)` after `gc_wdog_arm: feeding bound ... over`).
    Try a split on the host first:
    ```sh
    python3 -I tools/cts/imx8mp-gles3-gen.py --split functional.texture.wrap=4 > trial-table.txt
    python3 -I tools/cts/check-imx8mp-gles3-tree.py -q --table trial-table.txt
    ```
    `--split <group>=<N>` (repeatable; the group is a dEQP group without `dEQP-GLES3.`) caps the per-entry
    budget of every case under the group at ceil(cases under the group / N); an unknown group or a count below 1
    exits with `--split ...: no such group or bad part count`. For the real change add the group to `SPLIT` in
    `tools/cts/imx8mp-gles3-gen.py`, regenerate with `python3 -I tools/cts/imx8mp-gles3-gen.py >
    tools/cts/imx8mp-gles3-tree.txt`, run `python3 -I tools/cts/check-imx8mp-gles3-tree.py -q` (expected `...
    matched exactly once 42810` and `OK`; without `-q` it prints `entry <i> <chars> chars <n> cases <first
    pattern>` per entry) and commit the generator and the table together. A re-split renumbers every later entry
    and changes the table image: slices already recorded stay evidence for the old table, and the campaign
    restarts from step 1 on the new commit.

`tools/cts/cts-selftest.sh` runs the selftests of the merge, pipeline, gen, wrap, triage, preflight, report and
sessions tools (its rows 32-39), each as `bash <selftest>` with `TMPDIR` set.

### Rerunning a hung entry with the QPA echo, and what the runner does on each event

**The echo image (single-row reruns of entries that hung only).** The campaign image at `9bc82915` is built
without `CONFIG_DEQP_ECHO_QPA`, so its console carries no `qpa:` lines and the scan cannot name the case a hung
entry stopped in. The option is `config DEQP_ECHO_QPA` in `driver/samples/zephyr/deqp/Kconfig` (`default n`;
used by `driver/samples/zephyr/deqp/src/deqp_log.c` and `main.cpp`), and `tools/cts/imx8mp-deqp-build.sh` has no
variable for it. Its third argument is a Kconfig fragment passed as `-DEXTRA_CONF_FILE=<fragment>`, which Zephyr
reads after `prj.conf`, so the commit does not move. The `--table` form writes its own fragment and takes no
second one; so write the fragment yourself, outside the tree, with the same table line the `--table` form
writes plus the option:

```sh
# in the worktree of 9bc82915 (git worktree add --detach "$TMPDIR/yakogl-9bc82915" 9bc82915), as in step 1 of the build
cd "$TMPDIR/yakogl-9bc82915"
FRAG=$TMPDIR/es3-9bc82915-echo.conf                     # outside the tree, never committed
{ printf 'CONFIG_DEQP_CASE_TABLE="%s"\n' "$(grep -vE '^[[:space:]]*(#|$)' tools/cts/imx8mp-gles3-tree.txt | paste -sd';' -)"
  echo 'CONFIG_DEQP_ECHO_QPA=y'; } > "$FRAG"
cmp <(head -1 "$FRAG") "$IMX8MP_OUT/x2/es3-9bc82915.table.conf"   # the table line is the campaign's, byte for byte
IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh es3-9bc82915-echo 'dEQP-GLES3.info.*' "$FRAG"
```

The name `es3-9bc82915-echo` keeps it apart from `es3-9bc82915` (the build writes
`$IMX8MP_OUT/x2/es3-9bc82915-echo/`; the stock image is not overwritten). `IMX8MP_BOARD=x2` makes the build add
`CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, so `board.sh x2` still finds `gc_wdog_arm: armed`; `IMX8MP_CONSOLE=1` is
refused for the X2. Check `zephyr/.config` for `CONFIG_DEQP_ECHO_QPA=y` and for both `REPORT_ES2` switches
`is not set` (the build's `check-deqp-images` line). The table is unchanged, so entry numbers and selectors are
the stock image's. The echo costs seconds per image at the console's baud rate (the Kconfig help says "for a
short case filter only"), which is why the image is **only** for rerunning the one entry that hung, as
`TREE_ROWS=<NN>` with `TREE_IMAGE=$IMX8MP_OUT/x2/es3-9bc82915-echo/zephyr/zephyr.bin`, with the console
captured (`BOARD_UART`, or the console resource read as in "Armadillo-X2 campaign"); `tools/cts/qpa-from-uart.py`
rebuilds a `.qpa` from such a capture. It never runs a slice's full rows: the campaign's recorded rows stay
from the stock `9bc82915` image, and a rerun's verdict line is not merged in place of a row. The record of a
rerun says it used the echo image: its name, its sha256, the fragment's two lines and that the build was from
`9bc82915`. The echo image may time differently (slower), so its run time does not stand in for the stock row's.

**What the runner does on each event** (`tools/cts/imx8mp-gles3-board.sh tree`, which runs the entries one at a
time, over `tools/board.sh x2 tree`; `board.sh` itself is not changed). Return codes are `board.sh`'s: 0 done,
3 refused before the reboot, 4 the verdict is not `done`, 5 the board did not come back.

| Event | What it looks like | What the runner does | Verdict in the record |
| --- | --- | --- | --- |
| Hang of the GPU or the image | no end line; nothing ends the entry until the image's WDOG1 (600 s, `gc_wdog_arm: armed`) fires | nothing of its own: the hang is bounded by WDOG1, not by the runner. After the jump `board.sh x2` waits at most **1500 s** (`kexec_wait_back`: ping lost, ping back, ssh back) for Linux, which is the per-row bound; 600 s of WDOG1 is inside it | the reset board returns and the record is read: a record from before the reset gives `done`, `failed` or `died_after=<stage>`; none gives `no_record`. A hang that dEQP's GC recovery survives counts in `resets=` and reads `done_with_resets` |
| Abort (image faults) | `ZEPHYR FATAL ERROR` on a console, or the record ends early | the same bound; the image stops, WDOG1 is not fed, and the board resets inside 600 s | `died_after=<stage>`, `no_record` or `bad_record` (rc 4), as the record says; a console run reads `fatal` |
| Vivante back-end refusal (`NotSupported`) | a case result, not a runner event: the image carries on | nothing: it is counted in the record (`unsupported=`) | `done` with the NotSupported count in the tally; not a stop |
| WDOG1 reset | the board reboots in the middle of the entry (600 s without a feed) | the same wait for Linux; the entry's record is read after the return | `back_after` near 600 s plus boot; whether the entry then reads `done_with_resets` (the image counted the reset) or `died_after`/`no_record` (it did not) depends on the record, and either way the runner stops at once (below) |

The runner stops the chain at the first entry that failed to run: `board.sh` exits non-zero, or the verdict
line says `not_back`, `refused` or one containing `reset` (`done_with_resets`). It prints
`imx8mp-gles3-board: STOP e<NN> rc=<rc> verdict=<v>` and exits with that code; other verdicts (`failed`,
`done_stopped`, `died_after=...`, `no_record`) are results and the chain goes on. So an entry that ends in a
WDOG1 reset and reads `done_with_resets` ends that session; the next session starts at the next entry
(`TREE_ROWS=<NN+1>-...`) and the entry's row is the verdict line as it is, never rerun for a better one
(the rerun rule of step 11). A refusal (rc 3, before the reboot, nothing changed on the board) is retried by
`board.sh` `TREE_RETRIES` times, `TREE_RETRY_S` seconds apart. The code's default for the X2 is **0** retries
(`TREE_RETRIES_DEFAULT`; 60 for the Verdin), so a session that wants retries sets `TREE_RETRIES=10
TREE_RETRY_S=30` itself: ten tries, 300 s in all, then `refused; the chain stops` (exit 3, verdict `refused`).
The retry covers each name page's boot the same way. A board that did not come back inside the 1500 s (rc 5,
`not_back`, or `no_jump` when the jump itself failed) is never retried: the chain stops at once, no further
jump is made, and the session is reported as **needing a person**, as in "Armadillo-X2 campaign", step 6. A hang
that does come back through WDOG1 is not that case.

## Running a GLES3 slice on the Armadillo-X2

**Decision (owner, 2026-11-27): the Toradex Verdin iMX8M Plus is off the farm (since 2026-11-16, no return
date); the rest of this campaign runs on the Armadillo-X2**, which has the same i.MX 8M Plus and GC7000UL. Its
runs are `tools/board.sh x2` crash-route kexec runs (`boot=kexec-dev`), which `board.sh` labels `DEV` and
"(kexec-dev: a development run, never a row)"; **for this campaign they are rows**, and every record of them
says it was measured on the Armadillo-X2. Everything else stays: the campaign commit `9bc82915` (the campaign is
finished, not restarted: "Why the 9bc82915 campaign is finished and not restarted"), the table
`tools/cts/imx8mp-gles3-tree.txt`, the slice names `2026-11-imx8mp-gles3-9bc82915-rowsAA-BB` (the day a session
ran goes into `--run-date`), the stop rule, and steps 11-16 of "Running a GLES3 slice session". A tree may mix
Verdin and X2 slices at one commit (`imx8mp-gles3-merge.py --check` and `imx8mp-gles3-acceptance.sh` accept a
campaign recorded on both boards and name each slice's board); one slice is one board's session
(`imx8mp-gles3-slice.py` refuses lines of both boards).

The X2 slice procedure in short (each step is spelled out below and, for the `9bc82915` sessions, in "Running on
the Armadillo-X2: the 9bc82915 slices"):
- **Plan**: `python3 -I tools/cts/imx8mp-gles3-sessions.py --x2` lists the slices still to run, with the board.sh
  command line and a time budget each (`--x2-commit`, `--x2-month`, `--x2-headroom` and `--x2-setup` adjust it;
  `--rows`, `--sessions` and `--session-budget` do not combine with `--x2`). One session holds the board at a time.
- **Preflight**: `tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit "$COMMIT" --out "$IMX8MP_OUT"` must end
  `preflight: all ok`.
- **Image**: built in a worktree of `9bc82915` with `IMX8MP_BOARD=x2` (`imx8mp-deqp-build.sh`; it adds
  `CONFIG_GC_BOARD_WDOG_SELF_ARM=y` and refuses `IMX8MP_CONSOLE=1`); the image lands in `$IMX8MP_OUT/x2/`.
- **Run**: `tools/cts/imx8mp-gles3-board.sh --board x2 tree <dir>` (and `tally <dir>`), with `TREE_ROWS`,
  `TREE_IMAGE` and `BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt`; `X2_PING` and `X2_KEEP_KEY` for a host that
  reaches the board by ssh alone. Each row prints `board.sh x2 e<NN> rc=<n> verdict=<v> ...`; those lines are the
  slice's `verdicts.txt`. `DEQP_CASELIST` holds the full case list (`dEQP-GLES3-cases.txt` of a `DEQP_TARGET=null`
  build of VK-GL-CTS) so the failure-name pages' CRC names resolve against every case, not only the mustpass
  names (`yakogl-tools record`, read by `board.sh`).
- **Record**: `imx8mp-gles3-redact.py --fix` then `--check` on the records (`records/` is gitignored);
  `imx8mp-gles3-slice.py` writes the slice README, which carries the line `measured on the Armadillo-X2 (i.MX 8M
  Plus, GC7000UL) with tools/board.sh x2 (crash-route kexec)`.
- **Merge and accept**: `imx8mp-gles3-merge.py --check` accepts the Verdin and X2 slices together;
  `imx8mp-gles3-acceptance.sh` c1 fails an X2 slice without the README line above.

What differs from the Verdin route (`driver/tools/kexec-zephyr/README.md`, "The Armadillo-X2"): root logs in, no
`sudo`; nothing is installed; the loader, `snvs_lpgpr` and the image are copied into `/tmp/yakogl-kexec` (a tmpfs)
for each run and the reboot that ends the run removes them; the record is LPGPR1..3 read through `/dev/mem`, three
words (`w0 w1 w2`, no `w3`), so `begun` and `noresult` are `-` in `results.tsv` and a failure-name page holds four
names, not six; there is no remote power control. The Verdin rules "Do not use `kexec-dev`" and
`BOARD_BOOT=uboot-mmc` do not apply here. Whether WDOG1 resets a *hung* image on the X2 has not been seen yet (the
proof image has not been jumped): the first watchdog end of this campaign is also that proof.

Board constraints of every X2 session:
- nothing is written to the eMMC or to the U-Boot environment, and nothing outside the board's `/tmp` tmpfs
  (`/tmp/yakogl-kexec`); one exception exists today and is not this campaign's to change: `tools/board.sh` keeps
  its board lease in `/var/tmp/yakogl-board.lease`, and `/var/tmp` is on the eMMC on this board (the preflight's
  `info /var/tmp ...` line shows where it is);
- no kernel module is loaded or unloaded, Tailscale and `sshd` are not touched, no container runs (the readiness
  read refuses one), and no character is typed into the console (it stops U-Boot at its prompt);
- no reset from outside: the board's only way back from an image is its own watchdog (`gc_wdog_arm: armed`,
  WDOG1, 600 s) or the image's own reset at its end;
- a board that does not come back (`board.sh` rc 5, `the board did not come back`, or no ssh answer after the
  run) is reported as needing a person, and is **not retried**: stop the session, start no further slice.

Session steps (names only; `BOARD_HOST` comes from the board resource's environment, `BOARD_UART` from the console
resource's environment; never write their values):

1. **Image at the campaign commit** (once; in a worktree of `9bc82915`, as step 1 of the Verdin procedure):
   ```sh
   COMMIT=9bc82915e06367b46e3a62b644dbf2bb659d72ad; HEAD8=9bc82915
   git worktree add --detach ../yakogl-9bc82915 "$COMMIT"
   cd ../yakogl-9bc82915
   IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh --gles3 es3-$HEAD8 'dEQP-GLES3.info.*' \
     --table tools/cts/imx8mp-gles3-tree.txt         # -> $IMX8MP_OUT/x2/es3-9bc82915/zephyr/zephyr.bin
   # (--gles3 = DEQP_MODULE=gles3 with DEQP_STAGE1=$DEQP_STAGE1_GLES3, default $IMX8MP_OUT/deqp-stage1-gles3; the
   #  stage 1 is shared with the Verdin's)
   ```
   `IMX8MP_BOARD=x2` builds `armadillo_x2/mimx8ml8/a53` into `$IMX8MP_OUT/x2/` (never beside the Verdin's images)
   with `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`. Do not set `IMX8MP_CONSOLE=1` (the Verdin's UART3 fragment; the build
   refuses it with `x2`): the X2's console is UART2, from the sample's board conf. Every later command runs from the
   integration tip's checkout.
2. **The loader and the record tool** (once per checkout, never committed; `driver/tools/kexec-zephyr/README.md`):
   ```sh
   cd driver/tools/kexec-zephyr
   for t in kexec_zephyr snvs_lpgpr; do
     aarch64-linux-gcc -O2 -static -nostdlib -ffreestanding -fno-stack-protector -o $t $t.c
   done   # or: clang --target=aarch64-linux-gnu -fuse-ld=lld, the same flags
   ```
3. **Artefacts**: `tools/cts/imx8mp-gles3-artefacts.sh x2/es3-$HEAD8 | tee $TMPDIR/artefacts.txt`.
4. **Preflight** (read-only; with `BOARD_HOST` set it reads the board over ssh):
   ```sh
   tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit "$COMMIT" --out "$IMX8MP_OUT" | tee $TMPDIR/preflight.txt
   ```
   It must end `preflight: all ok`: the env, the stage 1 package, the table, the image
   `<out>/x2/es3-9bc82915/zephyr/zephyr.bin` with `gc_wdog_arm: armed`, both tools built, `the board is the
   Armadillo-X2 (model '...', fsl,imx8mp)` and `/tmp is a tmpfs`. It prints `note /boot medium guard does not apply
   on the X2` (the run writes nothing to `/boot`, the eMMC or the U-Boot env) and `note BOARD_UART is unset: the X2
   console is optional` when it is. A FAIL on the board check needs a person, not a retry.
5. **The slice's record directory and a dry run** (touches no board):
   ```sh
   IMG=$IMX8MP_OUT/x2/es3-$HEAD8/zephyr/zephyr.bin; S8=$(sha256sum "$IMG" | cut -c1-8)
   AA=01; BB=13; ROWS=0-12           # the slice: rowsAA-BB is TREE_ROWS=AA-1..BB-1 (table below)
   REC=records/x2/$(date -u +%Y%m%d-%H%M)-es3-$HEAD8-rows$AA-$BB-$S8
   TREE_ROWS=$ROWS TREE_IMAGE=$IMG tools/cts/imx8mp-gles3-board.sh --dry-run --board x2 tree "$REC"
   ```
   The wrapper prints `imx8mp-gles3-board: tools/board.sh --dry-run x2 tree tools/cts/imx8mp-gles3-tree.txt
   <dir>` and `board.sh x2: tree: 133 rows ...`; each row's plan ends with
   `/tmp/yakogl-kexec/kexec_zephyr /tmp/yakogl-kexec/zephyr.bin 0x60000000 --crash`.
   Optional, read-only: `tools/board.sh x2 status`.
6. **Run the slice** (two passes, as on the Verdin; `RUN_BOUND` is not read on `kexec-dev`, whose bound to Linux
   back is 1500 s):
   ```sh
   export IMX8MP_BOARD=x2 TREE_IMAGE=$IMG BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt
   export DEQP_CASELIST=<the full dEQP-GLES3 case list>     # CRC names in the pages resolve against every case
   # BOARD_UART: set it from the console resource's environment to capture UART2 (read only); leave it unset otherwise
   TREE_ROWS=$ROWS NAMES=0 tools/cts/imx8mp-gles3-board.sh tree "$REC" 2>&1 | tee "$REC.log"     # pass 1: the rows
   TREE_ROWS=$ROWS tools/cts/imx8mp-gles3-board.sh tree "$REC" 2>&1 | tee -a "$REC.log"          # pass 2: the name pages
   tools/cts/imx8mp-gles3-board.sh tally "$REC" | tee "$REC.tally.txt"
   ```
   Per row: `board.sh x2 e<NN> rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP
   resets=absent record=<w0>,<w1>,<w2> back_after=<n>s (kexec-dev: a development run, never a row)`. A page is a
   full rerun of its entry and names four failing cases, so a row with fails costs about one row time per four
   fails (at most 40 pages). The run directories are `$REC/<YYYYMMDD-HHMM>-e<NN>-<sha8>/`. With `BOARD_UART` set,
   scan the captures as step 10 of the Verdin procedure does; without it the record is the result and the README
   says recoveries were not observed. Then `python3 -I tools/cts/imx8mp-gles3-redact.py --check "$REC"` (`--fix`
   on a hit); `records/` is gitignored.
7. **The slice README** (no board):
   ```sh
   D=tools/cts/log/2026-11-imx8mp-gles3-$HEAD8-rows$AA-$BB
   python3 -I tools/cts/imx8mp-gles3-slice.py --commit "$COMMIT" --rows $AA-$BB --date <the session's day, UTC> \
     --run-date <the session's day, UTC> --window <HH:MM/HH:MM> --lines "$REC.log" --lines "$REC.tally.txt" \
     --records "$REC" --results "$REC/results.tsv" --artefacts $TMPDIR/artefacts.txt \
     --preflight $TMPDIR/preflight.txt --out "$D"
   cp "$REC/results.tsv" "$REC/rows.md" "$D/"
   python3 -I tools/cts/imx8mp-gles3-merge.py --check --partial "$D"
   ```
   The README says "measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh x2 (crash-route
   kexec)", names the owner's
   decision and its records as `records/x2/<dir>`; `imx8mp-gles3-acceptance.sh` c1 fails an X2 slice without that
   line. Steps 11-16 of "Running a GLES3 slice session" (rerun rule, commit contents, the not-pass and report
   tools, the split of an overrunning entry) apply unchanged.

The eleven slice names of the first plan on the X2 (`TREE_ROWS` for steps 5-6; the run advice is that of "The eleven
slices"; the slices actually run are the ones `imx8mp-gles3-sessions.py --x2` lists and the directories
`tools/cts/log/2026-11-imx8mp-gles3-9bc82915-rows*` hold):

| Slice | `AA`-`BB` | `TREE_ROWS` | Slice | `AA`-`BB` | `TREE_ROWS` |
| --- | --- | --- | --- | --- | --- |
| s01 | `01`-`13` | `0-12` | s07 | `68`-`83` | `67-82` |
| s02 | `14`-`16` | `13-15` | s08 | `84`-`95` | `83-94` |
| s03 | `17`-`34` | `16-33` | s09 | `96`-`107` | `95-106` |
| s04 | `35`-`51` | `34-50` | s10 | `108`-`122` | `107-121` |
| s05 | `52`-`57` | `51-56` | s11 | `123`-`133` | `122-132` |
| s06 | `58`-`67` | `57-66` | | | |

### Running on the Armadillo-X2: the 9bc82915 slices (plan #410)

Plan #410 finishes the `9bc82915` campaign on the X2: the three Verdin slices (`2026-11-imx8mp-gles3-9bc82915-rows01-13`,
`-rows17-34`, `-rows35-51`) stay, and the missing entries (13-15, 51-132) run on the X2 from an image of
`9bc82915` itself, named `2026-11-imx8mp-gles3-9bc82915-rowsAA-BB` like the Verdin slices. This is not the
`c29a5ffe` campaign of the next section. `imx8mp-gles3-merge.py --check` takes one commit per tree, so a
`9bc82915` X2 slice merges with the `9bc82915` Verdin slices and never with `c29a5ffe` slices. The first such
slice is `2026-11-imx8mp-gles3-9bc82915-rows14-16`, run 2026-11-27, 14:11-14:16 UTC. Its three rows were
`rc=0 verdict=done boot_verdict=complete resets=absent`, with `back_after` of 61, 41 and 65 s. It began
1,183 cases: 79 Pass, 1,104 Fail, 0 other, 0 without a result.

`9bc82915` runs on the X2 as it is. Its tree already has the X2 board (`armadillo_x2/mimx8ml8/a53`, its
devicetree identical to the tip's), the three-word record with DEQP_FAILS pages of four names
(`GC_RESULT_DEQP_FAILS_PER_PAGE` = `YK_RECORD_DEQP_FAILS_PER_PAGE_3W` under KEEP_LPGPR0), and `IMX8MP_BOARD=x2`
in `imx8mp-deqp-build.sh`. Only the runner and the loader come from the tip, as for every script of the
campaign.

Two things a host meets when it reaches the X2 only through an ssh forward (a lent machine, a ProxyCommand),
and the wrapper's knobs for them:
- **No ICMP.** `board.sh x2` waits after each jump with `ping -c1 -W1 <host>`, then ssh (`kexec_wait_back`).
  Without an answer to ping, every row ends rc 5 after 1500 s, a board that "did not come back".
  `X2_PING=ssh` (or the default `auto`, when the real ping gets no answer) puts `tools/cts/x2-ping/` first in
  `PATH`. Its `ping` answers when the board's sshd does, including a refusal at authentication.
- **A key in a tmpfs.** The board's `/root` is an overlay over a tmpfs. A key that connected adds to
  `/root/.ssh/authorized_keys` for a lease, as on a lent machine, is gone after the first jump's reboot, and
  every later row ends rc 5. `X2_KEEP_KEY=1` reads the persisted copy (`/live/rootfs/root/.ssh/authorized_keys`)
  and keeps it on the host. When the live file holds lines that copy lacks, it runs `persist_file
  /root/.ssh/authorized_keys` before the tree. After `board.sh`, whatever its rc, it puts the kept copy back
  with `persist_file` and checks its sha256; the live file keeps the session's key. A restore that cannot
  run (the board did not come back) prints the undo and exits 7 when `board.sh`'s rc was 0. That board then
  needs a person anyway. This is the one eMMC write of such a session, besides `board.sh`'s lease file: the
  file the farm keys are persisted in, rewritten and put back.

The session, from the integration tip's checkout (names only; `BOARD_HOST` from the board resource's environment):

```sh
COMMIT=9bc82915e06367b46e3a62b644dbf2bb659d72ad; HEAD8=9bc82915
AA=14; BB=16; ROWS=13-15                       # the slice: rowsAA-BB is TREE_ROWS=AA-1..BB-1
# 1. the image, in a worktree of the campaign commit (stage 1 first when it is missing: section 1, with CTS set)
git worktree add --detach "$TMPDIR/yakogl-$HEAD8" "$COMMIT"
(cd "$TMPDIR/yakogl-$HEAD8" &&
  IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-stage1.sh gles3 &&      # only without $DEQP_STAGE1's package
  IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh es3-$HEAD8 'dEQP-GLES3.info.*' \
    --table tools/cts/imx8mp-gles3-tree.txt)  # rc=0, check-deqp-images: the dEQP image recipes build what conformance needs
# 2. the loader and the record tool: step 2 of "Running a GLES3 slice on the Armadillo-X2"
# 3. artefacts, preflight (must end "preflight: all ok", with "image es3-9bc82915 is commit 9bc82915")
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-artefacts.sh es3-$HEAD8 > $TMPDIR/artefacts.txt
tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit "$COMMIT" --out "$IMX8MP_OUT" | tee $TMPDIR/preflight.txt
# 4. the records directory (records/ is gitignored; create records/x2 first) and a dry run
IMG=$IMX8MP_OUT/x2/es3-$HEAD8/zephyr/zephyr.bin; mkdir -p records/x2
REC=records/x2/$(date -u +%Y%m%d-%H%M)-es3-$HEAD8-rows$AA-$BB-$(sha256sum "$IMG" | cut -c1-8)
TREE_ROWS=$ROWS TREE_IMAGE=$IMG X2_PING=ssh X2_KEEP_KEY=1 tools/cts/imx8mp-gles3-board.sh --dry-run --board x2 tree "$REC"
# 5. pass 1 (the rows); pass 2 (the name pages) only for rows the pages can name (below)
export IMX8MP_BOARD=x2 TREE_IMAGE=$IMG BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt X2_PING=ssh X2_KEEP_KEY=1
export DEQP_CASELIST=<the full dEQP-GLES3 case list: dEQP-GLES3-cases.txt of a DEQP_TARGET=null build of VK-GL-CTS 93bca01>
TREE_ROWS=$ROWS NAMES=0 tools/cts/imx8mp-gles3-board.sh tree "$REC" > "$REC.log" 2>&1
IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh tally "$REC" > "$REC.tally.txt" 2>&1
python3 -I tools/cts/imx8mp-gles3-redact.py --fix "$REC"     # kexec.log carries the board's address
# 6. the slice
D=tools/cts/log/2026-11-imx8mp-gles3-$HEAD8-rows$AA-$BB
python3 -I tools/cts/imx8mp-gles3-slice.py --commit "$COMMIT" --rows $AA-$BB --date <day, UTC> --run-date <day, UTC> \
  --window <HH:MM/HH:MM> --lines "$REC.log" --lines "$REC.tally.txt" --records "$REC" --results "$REC/results.tsv" \
  --artefacts $TMPDIR/artefacts.txt --preflight $TMPDIR/preflight.txt --out "$D"
cp "$REC/results.tsv" "$REC/rows.md" "$D/"
python3 -I tools/cts/imx8mp-gles3-merge.py --check --partial tools/cts/log/2026-11-imx8mp-gles3-$HEAD8-rows*   # exit 0
python3 -I tools/cts/imx8mp-gles3-redact.py --check "$D"
```

`slice.py`'s X2 README opens with "Measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL), not the Verdin
i.MX8MP." Add `verdicts.txt` (the `board.sh x2 e<NN> rc=` lines), the `.license` files of `results.tsv` and
`rows.md`, and the session's notes (knobs, timeline, why pages were or were not run) by hand, as the
`rows14-16` README does. What `rows14-16` measured for the next sessions:
- **Rows cost a minute each.** From the jump to ssh: e13 60 s, e14 40 s, e15 65 s. `ping lost` came at 9 s
  every time, and Linux's uptime was 17-23 s at the read. The three rows took 4 min 35 s of wall time with
  staging and reads (`=== e13` at 14:11:08, `=== e15 rc=0` at 14:15:43). The X2 rates are close to the Verdin's for these entries (planner: 164, 132 and 171 s with the
  Verdin's boot included).
- **Pages.** A row's pages run until four names a page cover the fail count (`board.sh name_pages`), at most
  40 (160 names). A row with more fails than that is named only in part, so leave it at counts (`NAMES=0`
  pass only) as `rows14-16` did. All three of its rows were above 160. Run pass 2 (`NAMES` unset) when every
  row with fails is at or below 160.
- **The console delivers text on the X2.** UART2 printed the image's stamp, the selector, the filter and one
  `deqp: <status> <case>` line per case. When the console lease is the only client of the bridge, as in a
  connected task, `board.sh` cannot open it, so `BOARD_UART` stays unset and the README says recoveries were
  not counted. Naming many fails cheaply needs a host that can be `board.sh`'s `BOARD_UART`
  (`host:port` raw bridge) for a `NAMES=0` run with `tools/cts/deqp-uart-tally.py`.

## Armadillo-X2 campaign

**Superseded (plan #410):** this section describes the whole-tree restart at `05769bf2`, which was built on the host
only and is not part of the campaign. The campaign is `9bc82915` ("Why the 9bc82915 campaign is finished and not
restarted"); read that, "Running a GLES3 slice on the Armadillo-X2" and "Running on the Armadillo-X2: the 9bc82915
slices" for what to run. This section stays for the restart's figures and is not a procedure.

The restart would run the whole 133-entry tree on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) from **one** commit, **`05769bf2`**,
so the c1 check (133 entries from one commit) sees one commit. The slices are the eleven of "Running a GLES3 slice
on the Armadillo-X2": `2026-11-16-imx8mp-gles3-05769bf2-rowsAA-BB`, each `--commit 05769bf2c24a00a8c69c608c2310c0edab3f807c`.
The Verdin slices at `9bc82915` predate `832431bc` (how an X2 tree names its fails) and are not part of it.
**Every record of this campaign names the Armadillo-X2**: the
slice README (`imx8mp-gles3-slice.py`: "measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL) with tools/board.sh
x2 (crash-route kexec)"), `imx8mp-gles3-merge.py` (`--check`, `--notpass`, `--totals`: the line `measured on the
Armadillo-X2 (i.MX 8M Plus, GC7000UL)`), `imx8mp-gles3-report.py` (all four drafts), `imx8mp-gles3-artefacts.sh`
(`board x2: ...`) and the preflight (`info board x2: measured on the Armadillo-X2 ...`).

*History, not the campaign commit:* an earlier plan of this section named `c29a5ffe` (the `origin/main` tip of
2026-11-27) and slice names `2026-11-imx8mp-gles3-x2-c29a5ffe-rowsAA-BB`. No slice of this campaign uses either.

### Campaign commit and image

- **Commit**: `05769bf2c24a00a8c69c608c2310c0edab3f807c` (`05769bf2`), the only campaign commit. The table image
  is built from a worktree of it; the loader and the record tool are built from the integration tip checkout the
  session runs in, because `fa8dcf85` (the X2 interrupt allowance in `crash_irq.h`) is in the tip and not in
  `05769bf2`.
- **Image** (once; in a worktree of the campaign commit under the workspace or `$TMPDIR`, never `/tmp`):
  ```sh
  COMMIT=05769bf2c24a00a8c69c608c2310c0edab3f807c; C8=05769bf2
  git worktree add --detach "$TMPDIR/yakogl-$C8" "$COMMIT"; cd "$TMPDIR/yakogl-$C8"
  # stage 1 first, only if $DEQP_STAGE1/build/modules/gles3/libdeqp-gles3-package.a is missing
  # (CTS = a VK-GL-CTS checkout at 93bca01, e.g. DEQP_WORK's $DEPS/VK-GL-CTS):
  IMX8MP_BOARD=x2 DEQP_MODULE=gles3 CTS=<VK-GL-CTS> tools/cts/imx8mp-deqp-stage1.sh
  IMX8MP_BOARD=x2 DEQP_MODULE=gles3 tools/cts/imx8mp-deqp-build.sh es3-$C8 'dEQP-GLES3.info.*' \
    --table tools/cts/imx8mp-gles3-tree.txt     # -> $IMX8MP_OUT/x2/es3-05769bf2/zephyr/zephyr.bin
  ```
  Never set `IMX8MP_CONSOLE=1` with `x2` (the build refuses it). The image carries `gc_wdog_arm: armed`. A rebuilt
  image may differ in bytes; c1 asks for one commit, not one image, and the slice README records the sha256 it ran.
- **Loader and record tool** (once per checkout, gitignored, never committed), built from **the integration tip
  checkout the session runs in**, never from the `05769bf2` worktree:
  ```sh
  cd driver/tools/kexec-zephyr
  for t in kexec_zephyr snvs_lpgpr; do
    aarch64-linux-gcc -O2 -static -nostdlib -ffreestanding -fno-stack-protector -o $t $t.c
  done
  ```
  A loader built at `05769bf2` refuses the X2's `gpio-mxc` and `irqsteer` interrupts. With neither
  `aarch64-linux-gcc` nor `lld`: `clang --target=aarch64-linux-gnu -O2 -ffreestanding -fno-stack-protector -fno-pic
  -c -o $TMPDIR/$t.o $t.c && aarch64-zephyr-elf-ld.bfd -static -nostdlib -e _start -o $t $TMPDIR/$t.o`.
- **Stage 1** (`$DEQP_STAGE1`, here `$IMX8MP_OUT/deqp-stage1-gles3`): VK-GL-CTS `93bca01` (`tools/cts/deps.toml`)
  with the two yakogl patches, shared with the Verdin's.

### One slice session, in this order

Names only: `BOARD_HOST` comes from the board resource's environment (`target:x2`), `BOARD_UART` from the console
resource's (`target:x2-console`, the X2's UART2); never write their values into a file, a README or a commit.
`TREE_ROWS` counts entries from 0 (comma ranges are allowed: `13,57-60`); the slice name counts table rows from 1.

```sh
COMMIT=05769bf2c24a00a8c69c608c2310c0edab3f807c; C8=05769bf2
IMG=$IMX8MP_OUT/x2/es3-$C8/zephyr/zephyr.bin
AA=01; BB=13; ROWS=0-12                              # the session's slice (table below)
```

1. **The image** at `05769bf2`: reuse `$IMG` when it is there; otherwise build it as "Campaign commit and image"
   says (in a worktree of `05769bf2`). Every later step runs from the integration tip's checkout.
2. **The loader and the record tool**, once per checkout, built from the tip checkout the session runs in as
   "Campaign commit and image" says, never from the `05769bf2` worktree.
3. **Artefacts**: `IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-artefacts.sh es3-$C8 > $TMPDIR/artefacts.txt`; its
   image line must carry the sha256 of step 1.
4. **Preflight** (read-only; with `BOARD_HOST` set it reads the board's device-tree model and `/tmp`):
   `tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit "$COMMIT" --out "$IMX8MP_OUT" | tee $TMPDIR/preflight.txt`.
   It must end `preflight: all ok`, with `ok   the board is the Armadillo-X2 (model '...', fsl,imx8mp)` and
   `ok   /tmp is a tmpfs`. A FAIL on the board check needs a person, not a retry.
5. **Dry run** (touches no board): `REC=records/x2/$(date -u +%Y%m%d-%H%M)-es3-$C8-rows$AA-$BB-$(sha256sum "$IMG" | cut -c1-8)`,
   then `TREE_ROWS=$ROWS IMX8MP_BOARD=x2 tools/cts/imx8mp-gles3-board.sh --dry-run tree "$REC"`: the wrapper's
   `tools/board.sh --dry-run x2 tree ...` line, then only the slice's rows.
6. **Run the slice**, two passes as before:
   ```sh
   export IMX8MP_BOARD=x2 TREE_IMAGE=$IMG BOARD_MUSTPASS=tools/cts/gles3-mustpass.txt
   # BOARD_UART: set it from the console resource's environment (UART2, read only) to capture the console
   TREE_ROWS=$ROWS NAMES=0 tools/cts/imx8mp-gles3-board.sh tree "$REC" 2>&1 | tee "$REC.log"     # pass 1: the rows
   TREE_ROWS=$ROWS tools/cts/imx8mp-gles3-board.sh tree "$REC" 2>&1 | tee -a "$REC.log"          # pass 2: the name pages
   tools/cts/imx8mp-gles3-board.sh tally "$REC" | tee "$REC.tally.txt"
   ```
   **`RUN_BOUND`**: the recipe's slice notes give `RUN_BOUND=800` for the Verdin's `uboot-mmc` route; `board.sh
   x2` (`kexec-dev`) does not read it: it waits at most 1500 s for Linux after each jump, and WDOG1 (600 s,
   `gc_wdog_arm: armed`) is the image's own bound. Leave it unset; a risk row that needs longer than 1500 s
   back is a board that did not come back (rc 5): stop the session, no retry.
   **No second jump after a `not_back`.** If a row ends `not_back` (or rc 5, `the board did not come back`), stop
   the session: do not rerun that row, start no later row or slice, and do not retry the jump. s07's board came
   back only about 3.5 h after a `not_back`; a second jump on a board in an unknown state risks bricking it.
   Report it as needing a person.

   **The X2 console is read through the console MCP.** On the runner machines the X2's UART2 is reachable only
   through the console resource (target `x2-console`, via the console MCP), not as a local `BOARD_UART` device:
   leave `BOARD_UART` unset for `board.sh`. Read the console through the MCP during and after the run, note what
   it showed (recoveries, watchdog stops, or nothing) in the slice README's words, and save nothing from it into
   the tree: no `console.txt`, `e<NN>.console.txt` or `console-scan.txt` is committed for an X2 session read this
   way.
7. **Scan the console** when `BOARD_UART` was set: `python3 -I tools/cts/imx8mp-console-scan.py --fail-dark --watch
   <the slice's risk entries, 0-based> $(ls -d "$REC"/*/ | grep -v -e '-p[0-9]\+-[0-9a-f]\{8\}/$') | tee
   $TMPDIR/console-scan.txt`. Use `--fail-dark` on every X2 session with a console: an empty or NUL-only capture
   then exits 1 (`console dark`) instead of reading as a clean console, and the README says recoveries were not
   observed for those rows. Without `BOARD_UART` there is nothing to scan: the record is the result. Then
   `python3 -I tools/cts/imx8mp-gles3-redact.py --check "$REC"` (`--fix` on a hit).
8. **The slice directory** `tools/cts/log/2026-11-16-imx8mp-gles3-05769bf2-rowsAA-BB/` (rows from 1, two digits
   below 100: `rows01-13`, `rows96-96`, `rows123-128`):
   ```sh
   D=tools/cts/log/2026-11-16-imx8mp-gles3-$C8-rows$AA-$BB
   python3 -I tools/cts/imx8mp-gles3-slice.py --commit "$COMMIT" --rows $AA-$BB --date <the session's day, UTC> \
     --window <HH:MM/HH:MM> --lines "$REC.log" --lines "$REC.tally.txt" --records "$REC" \
     --results "$REC/results.tsv" --artefacts $TMPDIR/artefacts.txt --preflight $TMPDIR/preflight.txt --out "$D"
   cp "$REC/results.tsv" "$REC/rows.md" "$D/"
   python3 -I tools/cts/imx8mp-gles3-merge.py --check --partial "$D"    # exit 0; prints the X2 line
   ```
   `slice.py` takes the slice name from `--out` when it is this form for C and the rows; the README then says
   "measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)" and holds the 40-hex commit. With a console, add the
   `e<NN>.console.txt` copies and `console-scan.txt` as step 12 of the Verdin procedure says. `merge --check
   --partial` must exit 0 and print `measured on the Armadillo-X2 (i.MX 8M Plus, GC7000UL)` before its `checked ...`
   line. Steps 11-16 of "Running a GLES3 slice session" (rerun rule, commit contents, not-pass and report tools,
   the split of an overrunning entry) apply unchanged; a re-split changes the table and so the image: it needs a
   new campaign commit, not a patched image.

### The sessions

Ten normal sessions in this order, then the risk session (s13) last, which runs every hang- and watchdog-risk
entry **one entry per invocation** (`TREE_ROWS=13`, then `14`, ...; one slice directory per range below):

| Plan item | Slice directory (`...-05769bf2-rows...`) | `TREE_ROWS` |
| --- | --- | --- |
| s07 (first; checks the pipeline end to end) | `rows01-13` | `0-12` |
| s08 | `rows17-34` | `16-33` |
| s09 | `rows35-51` | `34-50` |
| s11 | `rows52-57` and `rows129-133` (two directories) | `51-56`, `128-132` |
| s12 | `rows62-72` | `61-71` |
| s14 | `rows73-85` | `72-84` |
| s02 | `rows86-95` | `85-94` |
| s06 | `rows97-110` | `96-109` |
| s10 | `rows111-122` | `110-121` |
| s13 (risk, last) | `rows14-16`, `rows58-61`, `rows96-96`, `rows123-128` | `13`..`15`, `57`..`60`, `95`, `122`..`127`, one at a time |

### Probe of 2026-11-29: entry e00 alone at the tip (measured on the Armadillo-X2)

One jump, from a lent task machine (ssh forward only, console through the console MCP, HDMI through the KVM),
with stage 1, the table image and the loader built from the tip `7a8dd474` (image sha256 `806f0a83`, footprint
239,796,224 of the 268,435,456-byte crash window). Not a campaign row (the campaign commit is `05769bf2`); it
shows that the route works end to end and what a session must set.

- **Run**: `TREE_ROWS=0 NAMES=0 X2_PING=ssh X2_KEEP_KEY=1 tools/cts/imx8mp-gles3-board.sh tree "$REC"`, `BOARD_UART`
  unset. Verdict: `board.sh x2 e00 rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP
  resets=absent record=594b0814,0000012a,00000000 back_after=40s`; tally `begun 298 passed 298 failed 0 notsup 0
  other 0 noresult 0`. Timeline: `jump 0s, ping lost 8s, ping back 38s, ssh back 38s`; Linux's uptime was 20.6 s
  at the read. The wrapper took 90 s in all, staging and key restore included.
- **Console (MCP)**: a marker line written to the board's console device before the run was read back. After
  the kernel's `Starting crashdump kernel... Bye!` the image printed `sample: build tree=7a8dd4749
  table=6c5b8a70`, the GPC and GC7000 bring-up lines, `*** Booting Zephyr OS build af17c0c8aa2a ***`,
  `deqp: selector 0`, `deqp: case filter 'dEQP-GLES3.functional.attribute_location.*'`, one
  `deqp: Pass <case>` line per case with `yk-record:` lines between them, then `deqp: done: 298 passed, 0 failed,
  0 not supported, 0 warnings, complete=1`, `deqp: summary: 298 cases begun, 298 with a result, 0 without` and
  `I: sample done (0): resetting the SoC`. No recovery, watchdog or `E:` line. `gc_wdog_arm: armed` is not on
  the console (printed before its first line), as before. U-Boot then printed `WDT:   Started with servicing
  (10s timeout)` and `reset cause: watchdog`: that is the image's own reset at its end, so **WDOG1 expiring on a
  hung image is still not observed on the X2**.
- **Record words**: before the run LPGPR0..3 read `dead0002 594b0810 000a001e 00000000` (an earlier run's
  record); after it `dead0002 594b0814 0000012a 00000000`. LPGPR0 is unchanged.
- **Linux's watchdog cannot be read**: `/sys/class/watchdog/watchdog0` (`30280000.watchdog`) has no `state`,
  `timeout` or `timeleft` (`CONFIG_WATCHDOG_SYSFS` is not set), a `/dev/mem` read of WDOG1 is refused (the
  `imx2-wdt` driver holds the region), and no process holds `/dev/watchdog`
  (`CONFIG_WATCHDOG_HANDLE_BOOT_ENABLED=y`: the kernel services the watchdog U-Boot started). A session records
  that much and no register value.
- **Display (KVM)**: Linux's boot console at 1920x1080 before and after; no screenshot fell inside the run
  (the board was back 38 s after the jump). A dEQP row is too short to judge by the screen: use the console.
- **`X2_KEEP_KEY=1` is required on a lent machine.** The lease's key was in the live `authorized_keys` only (10
  lines against 8 persisted). Without the knob the board comes back from the jump and refuses the key:
  `tools/cts/x2-ping/ping` answers, ssh does not, and `board.sh` waits its 1500 s and reports a board that "did
  not come back" although it is up. Before calling a board lost, read the console (a login prompt means it
  booted) and the screen. With the knob the persisted file was back byte for byte after the run (sha256
  checked by the wrapper).
- **Bound the wait yourself**: `board.sh x2` has no knob for its 1500 s. Run the wrapper under `timeout <s>`
  when a session's limit is shorter; if `timeout` ends it, the key restore has not run (the kept copy is in
  `$TMPDIR/x2-keep-key.*`).
- **Build from nothing** on a 4-core machine: VK-GL-CTS `93bca01` with `fetch_sources.py` 2 min, the gles3
  stage 1 4.5 min, the table image 2 min. The loader was built with the `clang -c` and `aarch64-zephyr-elf-ld.bfd`
  commands of "Campaign commit and image" (this clang has no `lld`).

## RGBA32 two-plane sampling run (one session)

Once the flip (RGBA32F/UI/I in `GC_SAMPLED_TEXFMTS`, items gc-w128-flip and gc-w128-guard) is on `origin/main`, the
GC7000UL samples these formats as two G32R32 planes. Nothing of this has run on the board. The run needs one
session, one commit and one GL client at a time, under the rules of "Running a GLES3 slice session". Results go in
the board session, not in the commit that adds this section.

1. **Build from a commit with the flip.** `git fetch origin`, then `COMMIT=$(git rev-parse origin/main)` and
   `HEAD8=${COMMIT:0:8}`, only when `git log origin/main` shows the flip and the guard. Check that
   `git rev-parse HEAD` equals `$COMMIT`. Both images below come from this one commit. Before the flip the first
   four sub-checks of step 2 fail by design.

2. **The `w128tex` case** (gl_test case 244; code, values and check numbering in
   `driver/tools/pvrlab/gl_test_es3_w128tex.inc`, described in `driver/tools/pvrlab/README.md`):
   ```sh
   tools/cts/imx8mp-gltest-build.sh w128tex-$HEAD8 244
   SEL=0 BOARD_BOOT=uboot-mmc tools/board.sh imx8mp run $IMX8MP_IMG_OUT/w128tex-$HEAD8/zephyr/zephyr.bin <logdir> w128tex
   ```
   `BOARD_HOST`, `BOARD_UART` and the output directories come from the environment. Expected verdict lines:
   ```
   gl_test: w128tex: rgba32f sampler2D: PASS (16 of 16 texels)
   gl_test: w128tex: rgba32ui usampler2D: PASS (16 of 16 texels)
   gl_test: w128tex: rgba32i isampler2D: PASS (16 of 16 texels)
   gl_test: w128tex: rgb32f sampler2D, alpha 1.0: PASS (16 of 16 texels)
   gl_test: w128tex: swizzle refused: PASS (0 of 4096 pixels changed, GL_NO_ERROR 0x0)
   gl_test: w128tex: 5 of 5 sub-checks pass
   ```
   With no console, the CASE record carries the first bad check: 1-16 rgba32f, 17-32 rgba32ui, 33-48 rgba32i,
   49-64 rgb32f, 65 the swizzle draw's GL error, 66 the pixels it changed. Settle a failure here before step 3: the
   failing sub-check names the format whose planes are wrong. If the swizzle key has landed, sub-check 5 is a drawn
   check (R and B swapped) and the case's README section says what it prints.

3. **The dEQP case list.** The flip reaches 178 dEQP-GLES3 cases (56 sized, 122 specification); 51 RG32I/UI
   cases sit beside them and are not expected to move. They are table entries 70-80 and 94-103 of
   `tools/cts/imx8mp-gles3-tree.txt` (entries count from 0, as `TREE_ROWS` does). Check the numbers against the
   table of the commit you build, with `python3 -I tools/cts/imx8mp-gles3-sessions.py` (each entry's first pattern
   names its format). Build the table image (slice session step 4), then run the rows as in step 10:
   ```sh
   TREE_ROWS=70-80 TREE_IMAGE=$IMX8MP_OUT/es3-$HEAD8/zephyr/zephyr.bin \
     tools/cts/imx8mp-gles3-board.sh tree records/imx8mp/es3-$HEAD8-rows70-80 2>&1 | tee records/imx8mp/es3-$HEAD8-rows70-80.log
   TREE_ROWS=94-103 TREE_IMAGE=$IMX8MP_OUT/es3-$HEAD8/zephyr/zephyr.bin \
     tools/cts/imx8mp-gles3-board.sh tree records/imx8mp/es3-$HEAD8-rows94-103 2>&1 | tee records/imx8mp/es3-$HEAD8-rows94-103.log
   ```
   Then the console scan, the verdict reading and the commit of steps 10-12. Expect the sized and specification
   RGBA32 cases to move to pass, with zero recoveries. Still red whatever this run shows (RGBA32 render targets,
   not sampling): `fbo.color.*32*` (60 cases), `fbo.blit.conversion` (128) and `pbo.renderbuffer` (12). An entry
   that overruns the window is split as in step 16.

4. **Where the results go** (in the board session). The `w128tex` verdict lines and the tallies of the two row
   ranges replace their rows in `tools/cts/RESULTS.md` (current results only, no run log) and the summary in
   `tools/cts/STATUS.md`. A comment on GitHub issue #24 carries the commit and the result; the RC2 clause of
   `docs/es3-cts-failures.md` then moves from "host-done, i.MX8MP board run pending" to the measured result.

## ES 2.0 regression rows

These are separate and unchanged. Build with the gles2 stage 1 and no `DEQP_MODULE`, then run
`tools/cts/imx8mp-full-tree.txt` (29 rows) as described in `tools/cts/README.md`. What the run must show is
not "0 failures": it is **no entry worse than the stage-1 baseline**
`tools/cts/imx8mp-full-tree-29460f96.results.tsv`, which is itself not warning-free — 29 entries, 17,318
pass, 0 fail, 34 NotSupported and 19 other cases (the i.MX8MP row of `tools/cts/RESULTS.md`, "ES 2.0":
17,371 cases begun: the list plus 206 outside it). `tools/cts/imx8mp-es2-regress.py` compares a session
with that baseline per entry: `same` (same passed, same failed+other+noresult), `better` (more passed or
fewer bad cases, none worse), `WORSE` (fewer passed, more failed/other/noresult, or a row that is not
clean — `rc=0`, `verdict=done`, `resets` absent or 0), `missing` (no verdict line or no usable record for
the entry; pages are ignored, the last line of an entry wins). It prints one line per entry and the summary
`es2 regress: <n>/29 entries, <w> worse, <m> missing`, and exits 0 only when all 29 entries are present
with none worse. A pass is therefore `es2 regress: 29/29 entries, 0 worse, 0 missing` — the baseline's 34
NotSupported and 19 other cases stay expected, as does its 0 fail. The record words are printed bare, so the
tool checks them before it reads them: a `record=` that is not three or four hex words, a `w0` that is not a
DEQP record on a clean row, counts above the cases begun or the entry's total, or a `w1`/`w2` whose halves
read swapped against the baseline stops it with exit 2 and the entry named (an unknown encoding, never a
`better` or `WORSE` verdict); fix the reader or the capture, then compare again.

```sh
DEQP_STAGE1=<gles2 stage 1> tools/cts/imx8mp-deqp-build.sh wt-$HEAD8 'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt
TREE_IMAGE=$IMX8MP_OUT/wt-$HEAD8/zephyr/zephyr.bin tools/board.sh imx8mp tree tools/cts/imx8mp-full-tree.txt records/imx8mp/es2-$HEAD8
# after the run (it reads the directory's results.tsv) or after the commit (a README's or verdicts.txt's verdict lines):
python3 -I tools/cts/imx8mp-es2-regress.py records/imx8mp/es2-$HEAD8
```

### ES 2.0 regression rows on the Armadillo-X2 (plan #372 es2a and es2b, commit c29a5ffe)

The Verdin is off the farm, so the 29 rows run on the Armadillo-X2 (same i.MX 8M Plus and GC7000UL) through
`board.sh x2` (crash-route kexec, `boot=kexec-dev`). Every record of these rows says it was **measured on the
Armadillo-X2**. The baseline stays the Verdin's stage-1 `imx8mp-full-tree-29460f96.results.tsv`.
`imx8mp-es2-regress.py` and `imx8mp-es2-summary.py` read `board.sh x2` lines (three-word records, `begun` and
`noresult` as `-`) and judge them as the Verdin's. Their first line names the board: `es2 regress: board
Armadillo-X2 (baseline: Verdin i.MX8MP stage 1)`, and the summary adds `es2 summary: measured on the
Armadillo-X2 ...`. `imx8mp-gles3-sessions.py --gles2 --pages` estimates the 29 rows (the table and the mustpass,
not the board).

**Commit and image.** The commit is `c29a5ffe84f7d891fc84fe8b151b9eefedbb351d` (`c29a5ffe`). It is the ES 2.0
rows' commit only, not the GLES3 campaign commit (`05769bf2`). es2x2build built the image, and es2a rebuilt it
byte-identical, from a clean worktree of `c29a5ffe` under `$TMPDIR` (never `/tmp`):

```sh
export ZEPHYR_WS=<deps>/zephyr-ws ZEPHYR_VENV=$ZEPHYR_WS/.venv ZEPHYR_SDK_INSTALL_DIR=<deps>/zephyr-sdk-1.0.1 \
       IMX8MP_OUT=<deps>/imx8mp-out HAL_NXP_DIR=$ZEPHYR_WS/modules/hal/nxp \
       CTS=<deps>/VK-GL-CTS DEQP_STAGE1=$IMX8MP_OUT/deqp-stage1-gles2
COMMIT=c29a5ffe84f7d891fc84fe8b151b9eefedbb351d; HEAD8=c29a5ffe
git worktree add --detach "$TMPDIR/yakogl-$HEAD8" "$COMMIT"; cd "$TMPDIR/yakogl-$HEAD8"
IMX8MP_BOARD=x2 DEQP_MODULE=gles2 tools/cts/imx8mp-deqp-stage1.sh      # only without $DEQP_STAGE1's package
IMX8MP_BOARD=x2 tools/cts/imx8mp-deqp-build.sh es2-$HEAD8 'dEQP-GLES2.info.*' --table tools/cts/imx8mp-full-tree.txt
```

Figures from es2x2build, 2026-11-27:
- The gles2 stage 1 needs a **full** VK-GL-CTS checkout at `93bca018` with its externals. A sparse data
  checkout is not enough. It finished rc 0: 418 ninja steps in 4 min 55 s, into `$IMX8MP_OUT/deqp-stage1-gles2`.
- The image built rc 0 in 2 min 26 s, printing `imx8mp: 29 table rows`. It is
  `$IMX8MP_OUT/x2/es2-c29a5ffe/zephyr/zephyr.bin`: 10,775,248 bytes, sha256
  `9551fc493a6ba96b5a977c5dc5931cf09c664bc5f4b2dbaf3f6079667f2dad41`, with `gc_wdog_arm: armed`.
- Its config holds `CONFIG_BOARD="armadillo_x2"`, `CONFIG_GC_BOARD_WDOG_SELF_ARM=y`, `CONFIG_DEQP_REPORT_ES2=y`
  and `CONFIG_YAKOGL_REPORT_ES2=y`. Its stamps are `YAKOGL_SAMPLE_TREE=c29a5ffe`, `YAKOGL_SAMPLE_TABLE=6c5b8a70`
  and Zephyr `af17c0c8aa2a`.
- RAM: 228,200 KB of the 256 MiB window at `0x60000000` (87.05 %; `board.sh` footprint 233,676,800). A larger
  ES 2.0 image has about 33 MB left before it no longer fits.

The image name `es2-$HEAD8` replaces the Verdin block's `wt-$HEAD8` here. Either name works; the record
directories below use `es2`. A `DRYRUN=1` of `imx8mp-deqp-build.sh` on an empty `$IMX8MP_OUT` stops at its `cd`
into `$IMX8MP_OUT/x2` because that directory does not exist yet. Build stage 1 first, or create the directory.

**The session** has two halves, run from the integration tip's checkout. `BOARD_HOST` comes from the board
resource's environment. Never write its value.
- es2a runs entries 0-14 (`TREE_ROWS=0-14`) into `records/x2/<YYYYMMDD-HHMM>-es2-c29a5ffe-rows01-15-<sha8>`.
- es2b runs entries 15-28 (`TREE_ROWS=15-28`) into `...-rows16-29-<sha8>`.
- Their summaries are `tools/cts/log/2026-11-imx8mp-es2-x2-c29a5ffe-rows01-15/` and `-rows16-29/`.

```sh
IMG=$IMX8MP_OUT/x2/es2-c29a5ffe/zephyr/zephyr.bin; S8=$(sha256sum "$IMG" | cut -c1-8)   # 9551fc49
mkdir -p records/x2; REC=records/x2/$(date -u +%Y%m%d-%H%M)-es2-c29a5ffe-rows01-15-$S8
tools/cts/imx8mp-gles3-preflight.sh --board x2 --commit c29a5ffe84f7d891fc84fe8b151b9eefedbb351d --out "$IMX8MP_OUT"
TREE_ROWS=0-14 TREE_IMAGE=$IMG tools/board.sh --dry-run x2 tree tools/cts/imx8mp-full-tree.txt "$REC"
PATH=$PWD/tools/cts/x2-ping:$PATH         # only on an ssh-only host (the GLES3 wrapper's X2_PING=ssh does this)
TREE_ROWS=0-14 TREE_IMAGE=$IMG tools/board.sh x2 tree tools/cts/imx8mp-full-tree.txt "$REC" 2>&1 | tee "$REC.log"
python3 -I tools/cts/imx8mp-gles3-redact.py --check "$REC"       # --fix on a hit: kexec.log carries the address
python3 -I tools/cts/imx8mp-es2-summary.py "$REC"
python3 -I tools/cts/imx8mp-es2-regress.py "$REC"                  # one half: 15/29 entries, the rest missing
# after both halves are committed: the combined judgement over the two READMEs
python3 -I tools/cts/imx8mp-es2-regress.py tools/cts/log/2026-11-imx8mp-es2-x2-c29a5ffe-rows*
```

The preflight has no gles2 mode. In a gles2 session it prints 4 FAILs, all of them for GLES3 parts (the gles3
stage 1 and the GLES3 table image), which this session does not use. Its board checks still count:
`ok   the board is the Armadillo-X2 (model 'Atmark-Techno Armadillo-X2 Board', fsl,imx8mp)` and
`ok   /tmp is a tmpfs`. A dry run of the whole table (no `TREE_ROWS`) exits 0 in 613 lines with
`tree: 29 rows from tools/cts/imx8mp-full-tree.txt, build c29a5ffe` and 29 `=== eNN` entries, each
`boot kexec-dev (DEV)`. With `TREE_ROWS=0-14` it lists 15 rows.

**Expected lines.** Each row should print
`board.sh x2 e<NN> rc=0 verdict=done boot=kexec-dev DEV boot_verdict=complete result=record:DEQP resets=absent
record=<w0>,<w1>,<w2> back_after=<n>s (kexec-dev: a development run, never a row)`. The halves should give
`es2 regress: 15/29 entries, 0 worse, 14 missing` and `es2 regress: 14/29 entries, 0 worse, 15 missing`. Together
they should give `es2 regress: 29/29 entries, 0 worse, 0 missing`, the same pass as on the Verdin.

**What actually ran.** No `es2 regress: 29/29` line exists yet. On 2026-11-27 es2a ran e00 alone, with the
image above, into `records/x2/20261127-1304-es2-c29a5ffe-rows01-15-9551fc49`:
- The console showed `deqp: done: 9 passed, 0 failed, 0 not supported, 0 warnings, complete=1`, the baseline's
  e00. The image then reset the SoC itself, and Linux came back.
- No SNVS record was read. `board.sh` printed the one line
  `board.sh x2 e00 rc=5 verdict=not_back boot=kexec-dev DEV boot_verdict=not_back result=none resets=absent
  record=absent back_after=?s (kexec-dev: a development run, never a row)`.
- The board refused the task machine's ssh key after the reboot, so this is not a result of the GC7000UL.
- es2a stopped there without a retry, as the X2 rules say. es2b did not start.
- Neither `tools/cts/log/2026-11-imx8mp-es2-x2-c29a5ffe-rows01-15/` nor `-rows16-29/` exists.

The regress tool reads that line as a missing entry, not as `WORSE`, because the line has no record:
`es2 regress: 0/29 entries, 0 worse, 29 missing`, exit 1. Its first line is then `es2 regress: board not
named by the records`, because a line without a record does not name the board. The rerun is plan #372's items
es2a2 and es2b2, with the procedure x2keys2 finds.

**Where this differs from the Verdin block, as es2a found it:**
- **The ssh key does not survive the first jump.** The board's `/root` is an overlay over a tmpfs. A key that
  the lease added for a task machine lives only in that layer, so the reboot that ends every row erases it.
  Every row after the first, and even the first row's read-back, then ends with rc 5.
- **From a lent machine, run the table through the wrapper**: `tools/cts/imx8mp-gles3-board.sh --board x2 --table
  tools/cts/imx8mp-full-tree.txt tree "$REC"` with `TREE_IMAGE=$IMG X2_PING=ssh X2_KEEP_KEY=1` (`--table` needs
  `TREE_IMAGE`). It is the GLES3 wrapper's chain with this table: entry by entry, stopped at the first
  `not_back`, `refused` or reset, the persisted `authorized_keys` kept for the session and put back byte for byte
  afterwards (sha256 checked). connected does not put a lease key back by itself: a key line taken out of the
  live file stayed out (six refused logins in 90 s, 2026-12-05). The first whole tree run this way is main
  `64af0c76` on 2026-12-05, measured on the Armadillo-X2: 29 of 29 entries `verdict=done`, 17,371 begun, 17,318
  passed, 0 failed, 34 not supported, 19 other, every entry equal to the baseline and the 19 names the
  baseline's (`imx8mp-es2-regress.py` on `results.tsv` with the unknown no-result column as 0: `29/29 entries, 0
  worse, 0 missing`); the persisted file read the same sha256 before and after.
- A farm node whose key is in the board's persisted `authorized_keys` needs no `X2_KEEP_KEY` and may call
  `board.sh` directly, as the block above does. Never retry a `not_back`.
- **Without a console the tally's stage-1 gate cannot pass.** The three-word record holds counts and the names of
  the cases that are neither Pass nor NotSupported, no NotSupported names and no begun count, so `tools/board.sh
  x2 tally` ends `stage1: FAIL (NoResult 17165; crashes 19; NotSupported names not checkable)` on a clean tree:
  17,165 is the whole list unread by name, and the 19 are the `other` cases it cannot tell from crashes. Judge
  such a record by the per-entry counts against the baseline, or run with a console (`NAMES=0`).
- **`imx8mp-es2-regress.py` refuses a `DEQP_CASES` verdict line** (kind 9, entries 0 and 1 of an X2 tree: `w0 is
  kind 9, not a DEQP record`); give it the record's `results.tsv` instead.
- **The console cannot be captured from a task** while the lease's console tool holds the bridge's single
  connection: `board.sh x2`'s probe gets "busy", and `BOARD_UART` does not accept an `rfc2217://` address.
  Leave `BOARD_UART` unset and read the console through the console tool, as es2a did for e00. The README then
  says recoveries were not observed, and the record is the result.
