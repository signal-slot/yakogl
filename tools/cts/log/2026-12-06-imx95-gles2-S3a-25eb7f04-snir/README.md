# Verdin iMX95 dEQP-GLES2, rows T6S3R01-T6S3R15 on Zephyr from 25eb7f04, shader NIR switch on

Session S3a of the dEQP-GLES2 tree run of 2026-12-06 with `CONFIG_YAKOGL_MALI_SHADER_NIR=y` (issue #25324): rows T6S3R01 to T6S3R15 of
`tools/cts/mali-gles2-tree.txt` (the NanoPC-T6's `# image` rows, unchanged), one Zephyr image per
row, on the Toradex Verdin iMX95 (Mali-G310) on its Mallow carrier, each started by U-Boot's
one-shot hook from the eMMC. Times are host time (JST).

## What ran, against what

- Commit `25eb7f04` (`25eb7f044c712bfd38b5476c90639930e7b54b17`, branch `issue/25324`: main with the shader NIR line on top), built from a checkout of it:
  stage 1 `tools/cts/cts-build-zephyr.sh` with `BOARD=verdin_imx95/mimx9596/a55` (VK-GL-CTS 93bca018,
  the recipe of `tools/cts/deps.toml` `DEQP_WORK`), the firmware header from `driver/tools/mkmalifw.sh`
  (`MALI_CSFFW`, not committed), stage 2 `tools/cts/imx95-deqp-images.sh tools/cts/mali-gles2-tree.txt <img-dir>`
  with `-DCONFIG_YAKOGL_MALI_SHADER_NIR=y` added to each image's cmake line (no change to the tree or the table);
  every image's `zephyr/.config` has `CONFIG_YAKOGL_MALI_SHADER_NIR=y`.
- Every `.built` line ends `build=v0.1.0-6172-g25eb7f044c`; every console prints `vi95_deqp: build
  v0.1.0-6172-g25eb7f044c`. Lifetime 600 s (`fed until 600 s of uptime`) plus WDOG3's 60 s.

| label | sha256 of zephyr.bin (`.built`, equal to the staged file read back on the board) |
|---|---|
| T6S3R01 | a462ccd6c6cb21f8faa8641610e2ee3d6882ed1afa785049730e51d5e8c6234c |
| T6S3R02 | 8084c825b44b620583aadcf1bde41299e1289bc69a944f86e230f19582e5044a |
| T6S3R03 | bcd8188b9e22fff38cf44aee5292c596e0dcd6b669bead8dafc4605707ee7422 |
| T6S3R04 | 8cb449dfbbad0040e567aeaf2e5c30398a232a501a6edee506cfd4b8aecbf294 |
| T6S3R05 | 6284a7d6311de07956bf2997bb3d504b04cee76959838413d484869ef8a08d69 |
| T6S3R06 | 76ba71731f1d1aca33bbfc32eb85e976d4078c1b7aba182bfe0262d0720cd305 |
| T6S3R07 | 190ea936ffbb43e70ab7bc17bb375bf00a1f0e63a17b22488d0c978be718ae51 |
| T6S3R08 | 8e9200b57ecd45d4cc6645dd02bd6e57605ce1e36bc90c9a8af20fce659fb4f0 |
| T6S3R09 | 9458c80768f7d96d64b090e48d7fb73e82e4dedd6d430faa8aad4edd47ec91f1 |
| T6S3R10 | 6ca7ce05be69e3e5e3a18780975f6afcbd88d13f273fec9eef8bd21c8f386d9a |
| T6S3R11 | fa78c8ed4f7a9a055ec9305763e146d58187a24b7bb92bc864453aa1a9b4f1d9 |
| T6S3R12 | 383da77e841ad83a5bbcaa76c6182849a890b9d76b07dfe73b7f63e58beea4d7 |
| T6S3R13 | a6f6989fe45852f9d93ee6f85b440c80cba3eaa7f1f25f796cce408a7171bb1e |
| T6S3R14 | 16b264da37dae46dd6fef01165b2714c9d388c58a5a69ca179bf2698ecfc0af7 |
| T6S3R15 | 4a60ec0df393d34a4c9fcbb0b9422011cc1be53fc4adf843ebaec605d79d10cf |

## The route, per row

Host environment: `BOARD_HOST` (ssh to the board's Linux) and the console bridge as an RFC 2217
URL (names only). One console capture ran through the whole session. Per row:

1. ssh: `cat > /var/yakogl/<LABEL>.bin.part`, `sync`, `mv` to `/var/yakogl/<LABEL>.bin`; after
   `echo 3 > /proc/sys/vm/drop_caches` its sha256 equal to the host's;
2. `fw_setenv yako_file /var/yakogl/<LABEL>.bin; fw_setenv yako_once 1`, a marker line
   `yakogl-row-start <LABEL>` written to the console UART, `systemctl reboot`;
3. U-Boot's `bootcmd` (`run yako_hook; bootflow scan -b`) runs the hook: `yakogl-netboot: once=1`,
   `saveenv` (clears `yako_once`), `ext4load mmc 0:2 0xd0000000 <file>`, `yakogl-netboot: go
   0xd0000000`, `dcache off; icache flush; go`;
4. the image ends with PSCI `SYSTEM_RESET`; the board boots its Linux by itself; ssh answers
   from a new `boot_id`; `yako_once` read empty; the staged file removed.

`bootcmd` and the boot partitions were not written. At the end of the session `yako_once` is
empty and `yako_file` is back to the value found at its start.

## Files

- `console/<LABEL>.log`: the row's console from U-Boot's `yakogl-netboot: once=1` to the last
  line before the next `U-Boot SPL` banner, cut from the session capture by the marker line; the
  host time stamps are dropped. `tools/cts/imx95-redact-check.py --fix` then `--check`: clean.
  Each has a `.license` sidecar.
- `rows.tsv`: `tools/cts/imx95-rows-tsv.py --out rows.tsv --lifetime-s 600 console`; `--check`
  passes with 15 rows.
- `results.tsv`, `chunks.tsv`, `refusals.tsv`, `refusals/`, `extra.tsv`, `meta.txt`:
  `tools/cts/imx95-uart-slice.py --commit 25eb7f044c712bfd38b5476c90639930e7b54b17 --session S3a`.

## Per row

seconds = the uptime of the end line; `back` = seconds from the reboot until ssh answered from
the new boot. Counts from `results.tsv`.

| row | label | cases | Pass | Fail | NS | QW | Lost | verdict | end | seconds | back |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | T6S3R01 | 96 | 50 | 10 | 36 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 10 | 47 |
| 2 | T6S3R02 | 160 | 107 | 6 | 47 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 16 | 61 |
| 3 | T6S3R03 | 32 | 25 | 0 | 7 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 3 | 43 |
| 4 | T6S3R04 | 64 | 34 | 6 | 24 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 8 | 47 |
| 5 | T6S3R05 | 216 | 106 | 14 | 96 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 17 | 60 |
| 6 | T6S3R06 | 1 | 1 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 0 | 40 |
| 7 | T6S3R07 | 68 | 68 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 8 | 47 |
| 8 | T6S3R08 | 208 | 208 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 25 | 62 |
| 9 | T6S3R09 | 70 | 70 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 8 | 48 |
| 10 | T6S3R10 | 70 | 70 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 8 | 48 |
| 11 | T6S3R11 | 270 | 251 | 19 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 26 | 63 |
| 12 | T6S3R12 | 324 | 244 | 80 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 26 | 62 |
| 13 | T6S3R13 | 144 | 133 | 11 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 15 | 60 |
| 14 | T6S3R14 | 200 | 35 | 163 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 18 | 60 |
| 15 | T6S3R15 | 300 | 263 | 37 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 29 | 67 |

Per row, verbatim: the summary, the end line, the OSAL's and the library's counters.

```
T6S3R01: deqp: summary: 96 cases begun, 96 with a result, 0 without
T6S3R01: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R01: yakogl: draws refused 0
T6S3R01: yk-record: 594b0201 00000002 00000000 00000000
T6S3R01: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 10192 ms
T6S3R02: deqp: summary: 160 cases begun, 160 with a result, 0 without
T6S3R02: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R02: yakogl: draws refused 0
T6S3R02: yk-record: 594b0201 00000002 00000000 00000000
T6S3R02: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 15729 ms
T6S3R03: deqp: summary: 32 cases begun, 32 with a result, 0 without
T6S3R03: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R03: yakogl: draws refused 0
T6S3R03: yk-record: 594b0201 00000001 00000000 00000000
T6S3R03: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 3346 ms
T6S3R04: deqp: summary: 64 cases begun, 64 with a result, 0 without
T6S3R04: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R04: yakogl: draws refused 0
T6S3R04: yk-record: 594b0201 00000002 00000000 00000000
T6S3R04: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 7902 ms
T6S3R05: deqp: summary: 216 cases begun, 216 with a result, 0 without
T6S3R05: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R05: yakogl: draws refused 0
T6S3R05: yk-record: 594b0201 00000002 00000000 00000000
T6S3R05: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 16810 ms
T6S3R06: deqp: summary: 1 cases begun, 1 with a result, 0 without
T6S3R06: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R06: yakogl: draws refused 0
T6S3R06: yk-record: 594b0201 00000001 00000000 00000000
T6S3R06: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 457 ms
T6S3R07: deqp: summary: 68 cases begun, 68 with a result, 0 without
T6S3R07: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R07: yakogl: draws refused 0
T6S3R07: yk-record: 594b0201 00000001 00000000 00000000
T6S3R07: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 7996 ms
T6S3R08: deqp: summary: 208 cases begun, 208 with a result, 0 without
T6S3R08: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R08: yakogl: draws refused 0
T6S3R08: yk-record: 594b0201 00000001 00000000 00000000
T6S3R08: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 25158 ms
T6S3R09: deqp: summary: 70 cases begun, 70 with a result, 0 without
T6S3R09: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R09: yakogl: draws refused 0
T6S3R09: yk-record: 594b0201 00000001 00000000 00000000
T6S3R09: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 8413 ms
T6S3R10: deqp: summary: 70 cases begun, 70 with a result, 0 without
T6S3R10: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R10: yakogl: draws refused 0
T6S3R10: yk-record: 594b0201 00000001 00000000 00000000
T6S3R10: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 8470 ms
T6S3R11: deqp: summary: 270 cases begun, 270 with a result, 0 without
T6S3R11: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R11: yakogl: draws refused 0
T6S3R11: yk-record: 594b0201 00000002 00000000 00000000
T6S3R11: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 26142 ms
T6S3R12: deqp: summary: 324 cases begun, 324 with a result, 0 without
T6S3R12: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R12: yakogl: draws refused 0
T6S3R12: yk-record: 594b0201 00000002 00000000 00000000
T6S3R12: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 26006 ms
T6S3R13: deqp: summary: 144 cases begun, 144 with a result, 0 without
T6S3R13: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R13: yakogl: draws refused 0
T6S3R13: yk-record: 594b0201 00000002 00000000 00000000
T6S3R13: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 14567 ms
T6S3R14: deqp: summary: 200 cases begun, 200 with a result, 0 without
T6S3R14: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R14: yakogl: draws refused 0
T6S3R14: yk-record: 594b0201 00000002 00000000 00000000
T6S3R14: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 17647 ms
T6S3R15: deqp: summary: 300 cases begun, 300 with a result, 0 without
T6S3R15: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S3R15: yakogl: draws refused 0
T6S3R15: yk-record: 594b0201 00000002 00000000 00000000
T6S3R15: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 28941 ms
```

Session: 2221 cases in `results.tsv`: 1665 Pass, 346 Fail, 210 NotSupported.

## Resets

Row status: 15 done. Each row is its own boot
(a PSCI reset at its end); a `boot_id` changed after every row. No other reset unless the table says so.

Raw records (the whole session console with host time, the run log) stay outside the tree.
