<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# Forlinx OK3572-C dEQP-GLES2, rows T6S1R13-T6S1R24 on Zephyr from cb2fcc91

Part S1b of the dEQP-GLES2 tree on the Forlinx OK3572-C (Rockchip RK3572,
Mali-G310, GPU_ID 0xacb41000; board issue #27010): rows T6S1R13 to T6S1R24
of `tools/cts/mali-gles2-tree.txt`, one Zephyr image per row, started from
U-Boot's prompt by `tools/board.sh ok3572-c` through
`tools/cts/ok3572-deqp-images.sh --run`. Run on 2026-12-14, 23:32:42 to
23:57:16 UTC (host clock). Every row ran once and ended with the image's own
PSCI reset.

## What ran, against what

- Images: commit `cb2fcc91` (`cb2fcc9128c485f53b1c795060ed1f915afce8e4`),
  `main`'s tip on the run day, with no change on top. Stage 1
  `tools/cts/deps-env.sh --build --board ok3572_c DEQP_WORK` (VK-GL-CTS
  93bca018), stage 2 `tools/cts/ok3572-deqp-images.sh
  tools/cts/mali-gles2-tree.txt <img-dir> T6S1R13 ... T6S1R24`; the firmware
  header is made by the image's build from the pinned linux-firmware file.
- Build string: every `.built` line ends `build=cb2fcc912` and every
  `meta.txt` says `OK3572_DEQP_BUILD=cb2fcc912`; Zephyr `af17c0c8aa2a`. Each
  `zephyr.bin` is 13,602,296 bytes (`0xcf8df8`); lifetime 600 s plus WDT0's
  22.4 s.

| label | sha256 of zephyr.bin (`.built`) | md5 (the host's, and U-Boot's of the loaded bytes) |
|---|---|---|
| T6S1R13 | 4ec92161472007f1c6982c2ce6694a33b9358af905b1315eec49fbda135a9554 | 63729cfd0dbd86efe7cea2c512003bd1 |
| T6S1R14 | 81d4d0edf5ff11112c72f59682eef977937f14707c43846fb7daf5d5cc0be809 | 81fb76d0572b071c8bf6ea063c8000cb |
| T6S1R15 | 3c6f379d93274c0d6d641a250fcdf7b2c6b6015cf3f5f44f9cf246a26a5777ae | 3dfcc4d6bd04736b922fc570a4e890d0 |
| T6S1R16 | 2c26407789c89a6c5881895fb90c446b7e905f7db7ec29b087f53cb32de20da2 | d56e314cd74ceaad6844fe3a98a8664e |
| T6S1R17 | 8e46626dc40355742817eb6ebfda0d757a9102a52e86fa79eb57c66040abd41d | cbc8ebfcd5cfecf3eedfb97017d795cf |
| T6S1R18 | 9766dc7330bf94aca4ae42282baa143965f6cd472a7bccb6c65e038f3ddeef2f | e70a750afd94ab889eee69f74e537827 |
| T6S1R19 | 6136e39f1bd20430a76bf8ce96269cf06f926d2e66c84fa78f43105de75ce860 | 3d80baf40c921cff00a88b76d47d054c |
| T6S1R20 | 884203d77f350f792780f336b5554ef853e7535ccbe7bbbaaa93f81e7f08f4a3 | f92dc8e8b63afeebe0cf8e3c643cbd36 |
| T6S1R21 | 9d8107ab231502937316faa8d6ef4b59eb46440b9fa6215f48b665b4eedf56f7 | 8bd74d3b1a68c55554b3d8904946252f |
| T6S1R22 | ece295948cac39c082237580c6242162e2e6d48b5e379ea39adfa8c52ab3276d | 18cd03e9848f4bd3b3e76c20ac5780d5 |
| T6S1R23 | 0493e2f57b18af5f2437ddeb425888ced4e3bc234236b9f71072219ddbbbd8a2 | d1fe96897ca2b728456a22a50124c117 |
| T6S1R24 | d28a447b06f684568699de0a4df32b4b92e27e5f621ee33221d5dc315e701f55 | 162fa9d8a51db1f25c1894e12726df3f |

## The command

One `--run` per row, all into the same record directory:

```
BOARD_HOST=... BOARD_UART=file:<path> BOARD_END_RE='^deqp: (PASS|FAIL|OK)' \
    tools/cts/ok3572-deqp-images.sh --run --rows <one label> \
    tools/cts/mali-gles2-tree.txt <img-dir> records/ok3572-c/mali-gles2-tree
```

The farm's serial server held the console bridge's one client, so the
runner took the console from a file and the session agent did the console
steps through the server (`docs/notes/ok3572-c-uboot-route.md`, "When the
farm's serial server holds the bridge"): after `t_reboot` appeared in the
row's `meta.txt`, one message with the wait for U-Boot proper's banner
(from the server's current offset), three writes of four spaces, the wait
for `Loading Environment` and six writes of two spaces; `0` at Forlinx's
menu; then the row's `typed-lines.txt`, each line written whole without a
line ending, its echo matched, then the line ending: `ext4load mmc 0:8
0x60000000 /yakogl/once-<LABEL>-...bin` (`13602296 bytes read` on every
row), `md5sum 0x60000000 0xcf8df8` (the host's md5 on every row) and `go
0x60000000`. U-Boot stopped on the first cycle of every row. The image ends
with its PSCI reset and U-Boot boots Linux with nothing typed; `board.sh`
then sees ssh from a new boot and removes the staged file. Nothing was
stored in U-Boot's environment and nothing but `/userdata/yakogl` was
written (empty after the last row).

On T6S1R14 the banner wait was given no start offset and matched the
banner of T6S1R13's boot back into Linux; the keys went out late but still
before the autoboot check of T6S1R14's own cycle, which was stopped (the
first two-space write reached the console 46 bytes before that cycle's
banner and the five others after it). The later rows took the start offset
from `serial_status`.

## How the console file was made

The console file holds, per row, in this order, each part appended by
`tools/console_unescape.py --json` from the server's own `serial_read`
replies (each reply's byte count compared) except the third:

1. U-Boot proper's banner line of the stopped cycle.
2. The server's bytes from the prompt `=> ` before the ext4load to the
   line `OK3572:B console up (uart0 through the ns16550 driver)`
   inclusive: the typed lines, U-Boot's answers, the go, and the image's raw
   lines `OK3572:A1` / `OK3572:A2`.
3. The image's console after that line as the board's Linux kept it,
   `/sys/fs/pstore/console-ramoops-0` (`docs/notes/ok3572-c-uboot-route.md`,
   "The image's console through pstore"), read over ssh once Linux was back,
   its first line (`OK3572:B console up`, already in part 2) left out and
   each LF written as CRLF, as the UART sends it.
4. The SPL banner line of the next cycle and its `Starting kernel ...`
   line, from the server.

The pstore copy stands for the UART bytes because it is the same bytes:
on every row the server's offset of the end of the image's last line
(`ok3572_c: deqp done: PSCI SYSTEM_RESET at <n> ms (<f> feeds)`), read
back from the server, was exactly the offset of the `OK3572:B` line plus
the copy's length with CRLF line ends; on T6S1R18 a line in the middle
(`Test case '...texture.wrap.clamp_mirror_linear_pot_etc1'..`) was also
read back from the server at its computed offset. This cut the copying per
row from the whole console (up to 103 KB here) to about 530 bytes. Nothing
was cut from the image's part and nothing needed redaction beyond what
`tools/cts/ok3572-tree-slice.py` does.

## Per row

`tools/board.sh`'s verdict lines, verbatim (exit code 0 each):

```
board.sh ok3572-c T6S1R13 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=78s uptime=48s
board.sh ok3572-c T6S1R14 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=89s uptime=41s
board.sh ok3572-c T6S1R15 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=216s uptime=177s
board.sh ok3572-c T6S1R16 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=83s uptime=42s
board.sh ok3572-c T6S1R17 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=75s uptime=37s
board.sh ok3572-c T6S1R18 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=113s uptime=74s
board.sh ok3572-c T6S1R19 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=91s uptime=41s
board.sh ok3572-c T6S1R20 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=88s uptime=36s
board.sh ok3572-c T6S1R21 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=74s uptime=38s
board.sh ok3572-c T6S1R22 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=75s uptime=35s
board.sh ok3572-c T6S1R23 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=86s uptime=35s
board.sh ok3572-c T6S1R24 rc=0 verdict=done boot=uboot-mmc row boot_verdict=done result=console:image_end resets=absent record=absent back_after=88s uptime=38s
```

T6S1R15's longer `back_after`: the board's Linux was up but ssh answered
only at uptime 153 s; the image itself ran 12.4 s.

seconds = the uptime of the image's last line. Counts are the image's own
`deqp: done:` line; every row printed `deqp: summary: <n> cases begun, <n>
with a result, 0 without`.

| row | label | Pass | Fail | NotSupported | QualityWarning | the image's verdict | seconds |
|---|---|---|---|---|---|---|---|
| 13 | T6S1R13 | 36 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 1.3 |
| 14 | T6S1R14 | 112 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 5.8 |
| 15 | T6S1R15 | 80 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 12.4 |
| 16 | T6S1R16 | 192 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 15.0 |
| 17 | T6S1R17 | 90 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 14.7 |
| 18 | T6S1R18 | 58 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 3.5 |
| 19 | T6S1R19 | 278 | 65 | 0 | 0 | `deqp: FAILED (rc=-1)` | 25.5 |
| 20 | T6S1R20 | 310 | 26 | 0 | 0 | `deqp: FAILED (rc=-1)` | 26.6 |
| 21 | T6S1R21 | 272 | 22 | 0 | 0 | `deqp: FAILED (rc=-1)` | 11.5 |
| 22 | T6S1R22 | 250 | 44 | 0 | 0 | `deqp: FAILED (rc=-1)` | 16.2 |
| 23 | T6S1R23 | 203 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 28.4 |
| 24 | T6S1R24 | 374 | 0 | 0 | 0 | `deqp: OK (rc=0)` | 27.0 |

No GPU restart, no tiler OOM and no watchdog reset on any row
(`osal(mali): restarts 0 ... tiler OOMs 0 grown, 0 with no chunk ... CS
stops refused 0` on all twelve). No crash, no hang, no lost result.

### Not-pass cases

All 157 not-pass cases are `Fail` with `Compile failed`, all under
`dEQP-GLES2.functional.uniform_api.` (rows 19 to 22): shaders the Valhall
code generator refuses (`yakogl-refusal: compile errno=-134 ... online
shaderc: the code generator refused this fragment shader`). The reasons the
refusal lines give, over the four rows:

- `a gl_FragColor lane other than the varying's own lane or a constant is
  not lowered yet` (most of them);
- `a cube map look-up through a sampler array element other than the first
  is not lowered yet` (the `sampler2D_samplerCube_*` cases);
- `a fragment colour of more than 255 vectorised operations and operands is
  not lowered yet`;
- `an integer or boolean value is not lowered yet` (T6S1R19);
- `arithmetic other than +, -, * and a dot or matrix product (in a fragment
  shader: +, -, * and abs)`;
- `a shader of more than 2048 IR values (or 1536 instructions before
  selection)` (T6S1R19).

The cases by group (`cases.tsv` has each one by name with its detail):

- T6S1R19 (65): `info_query.{array_in_struct, basic_struct,
  multiple_nested_structs_arrays, nested_structs_arrays, struct_in_array,
  unused_uniforms}.*` (15), `random.*` (44),
  `value.assigned.basic_array_assign_{full,partial}.array_in_struct.*` (6).
- T6S1R20 (26): `value.assigned.by_pointer.{get_uniform,render}.{array_in_struct,
  basic_struct, multiple_nested_structs_arrays, nested_structs_arrays,
  struct_in_array}.*`.
- T6S1R21 (22): `value.assigned.by_value.{get_uniform,render}.{array_in_struct,
  basic_struct, multiple_nested_structs_arrays, nested_structs_arrays,
  struct_in_array}.*` (20), `value.assigned.unused_uniforms.*` (2).
- T6S1R22 (44): `value.initial.{get_uniform,render}.{array_in_struct,
  basic_struct, multiple_nested_structs_arrays, nested_structs_arrays,
  struct_in_array}.*`.

## Files

- `<LABEL>.console.txt`: the serial console of the row from
  `## Starting application` to the image's last line, redacted by
  `tools/cts/ok3572-tree-slice.py`, from the console file made as above.
- `cases.tsv`: `tools/cts/slices.py cases`, from the twelve consoles.
- `slice.txt`: the slice's header.

## Resets, span

The board rebooted twice per row, both asked for (Linux's `reboot`, the
image's PSCI reset). `back_after` holds the agent's typing and the copying
of the console; the images themselves ran 1.3 to 28.4 s.
