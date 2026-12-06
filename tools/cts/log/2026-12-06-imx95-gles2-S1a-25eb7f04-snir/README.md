# Verdin iMX95 dEQP-GLES2, rows T6S1R01-T6S1R12 on Zephyr from 25eb7f04, shader NIR switch on

Session S1a of the dEQP-GLES2 tree run of 2026-12-06 with `CONFIG_YAKOGL_MALI_SHADER_NIR=y` (issue #25324): rows T6S1R01 to T6S1R12 of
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
| T6S1R01 | 0b201e2eb04642036cdd2c2fda3f666578707f4f72da2680282195f9413dd84c |
| T6S1R02 | bb62227f59935fb42ca227d0ac0fae21f52cfef64728fc04fc1c9b867353a2c6 |
| T6S1R03 | e2b6e880a65ba444739284b5edbe3390d2cd00edce569732209d39b54b1b9179 |
| T6S1R04 | 157c166e192f07b710469974949a09e4f6821d00be26f2aa6428d379a5d538b3 |
| T6S1R05 | f8756e4c94c5d5e6e7cc55547e23cecc9b2e21400c946b3479005be56d86c483 |
| T6S1R06 | 1911a42968ff63537ae750a52ac7b58217a66e47d23bd34367b21ec197ebc767 |
| T6S1R07 | 9fe74f75dffad12f904c017e7fc51f5f5e22da7afd47bfc2b37c48976582bc2b |
| T6S1R08 | 02cb253fff7c8e730223ec2e847fc7bf2c0d2a5544de7f27afdf9f1352738bbe |
| T6S1R09 | 838a98d9e5d953cdbee4493dd23d6f977caf7b2e9768aa42bde91b18ac0e2f3e |
| T6S1R10 | 866c6f81f035fbdfa348e56e75b3ee7745d385dacd476d24487db62099def865 |
| T6S1R11 | a31461f74daa2e5a0058705306c2c296b34c60f2982598c834a27a0749facbea |
| T6S1R12 | d1ed9aa645e8412be12d125318309b07de2bc42f7cfce23b4f5cbbd6f5793ae2 |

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
  passes with 12 rows.
- `results.tsv`, `chunks.tsv`, `refusals.tsv`, `refusals/`, `extra.tsv`, `meta.txt`:
  `tools/cts/imx95-uart-slice.py --commit 25eb7f044c712bfd38b5476c90639930e7b54b17 --session S1a`.

## Per row

seconds = the uptime of the end line; `back` = seconds from the reboot until ssh answered from
the new boot. Counts from `results.tsv`.

| row | label | cases | Pass | Fail | NS | QW | Lost | verdict | end | seconds | back |
|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | T6S1R01 | 224 | 216 | 0 | 8 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 21 | 60 |
| 2 | T6S1R02 | 264 | 264 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 26 | 63 |
| 3 | T6S1R03 | 349 | 349 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 38 | 81 |
| 4 | T6S1R04 | 101 | 101 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 11 | 47 |
| 5 | T6S1R05 | 392 | 390 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 8 | 43 |
| 6 | T6S1R06 | 319 | 319 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 26 | 63 |
| 7 | T6S1R07 | 89 | 65 | 5 | 16 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 187 | 221 |
| 8 | T6S1R08 | 1 | 0 | 0 | 1 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 0 | 40 |
| 9 | T6S1R09 | 361 | 345 | 0 | 9 | 3 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 18 | 61 |
| 10 | T6S1R10 | 396 | 394 | 2 | 0 | 0 | 0 | `deqp: FAILED (rc=-1)`, `deqp: FAIL rc=-1` | done | 9 | 48 |
| 11 | T6S1R11 | 40 | 40 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 3 | 40 |
| 12 | T6S1R12 | 248 | 248 | 0 | 0 | 0 | 0 | `deqp: OK (rc=0)`, `deqp: PASS` | done | 43 | 80 |

Per row, verbatim: the summary, the end line, the OSAL's and the library's counters.

```
T6S1R01: deqp: summary: 224 cases begun, 224 with a result, 0 without
T6S1R01: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R01: yakogl: draws refused 0
T6S1R01: yk-record: 594b0201 00000001 00000000 00000000
T6S1R01: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 20930 ms
T6S1R02: deqp: summary: 264 cases begun, 264 with a result, 0 without
T6S1R02: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R02: yakogl: draws refused 0
T6S1R02: yk-record: 594b0201 00000001 00000000 00000000
T6S1R02: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 26111 ms
T6S1R03: deqp: summary: 349 cases begun, 349 with a result, 0 without
T6S1R03: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R03: yakogl: draws refused 0
T6S1R03: yk-record: 594b0201 00000001 00000000 00000000
T6S1R03: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 37996 ms
T6S1R04: deqp: summary: 101 cases begun, 101 with a result, 0 without
T6S1R04: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R04: yakogl: draws refused 0
T6S1R04: yk-record: 594b0201 00000001 00000000 00000000
T6S1R04: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 11432 ms
T6S1R05: deqp: summary: 392 cases begun, 392 with a result, 0 without
T6S1R05: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R05: yakogl: draws refused 0
T6S1R05: yk-record: 594b0201 00000001 00000000 00000000
T6S1R05: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 7541 ms
T6S1R06: deqp: summary: 319 cases begun, 319 with a result, 0 without
T6S1R06: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R06: yakogl: draws refused 0
T6S1R06: yk-record: 594b0201 00000001 00000000 00000000
T6S1R06: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 26039 ms
T6S1R07: deqp: summary: 89 cases begun, 89 with a result, 0 without
T6S1R07: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R07: yakogl: draws refused 0
T6S1R07: yk-record: 594b0201 00000002 00000000 00000000
T6S1R07: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 187120 ms
T6S1R08: deqp: summary: 1 cases begun, 1 with a result, 0 without
T6S1R08: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R08: yakogl: draws refused 0
T6S1R08: yk-record: 594b0201 00000001 00000000 00000000
T6S1R08: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 365 ms
T6S1R09: deqp: summary: 361 cases begun, 361 with a result, 0 without
T6S1R09: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R09: yakogl: draws refused 0
T6S1R09: yk-record: 594b0201 00000001 00000000 00000000
T6S1R09: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 17769 ms
T6S1R10: deqp: summary: 396 cases begun, 396 with a result, 0 without
T6S1R10: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R10: yakogl: draws refused 0
T6S1R10: yk-record: 594b0201 00000002 00000000 00000000
T6S1R10: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 8528 ms
T6S1R11: deqp: summary: 40 cases begun, 40 with a result, 0 without
T6S1R11: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R11: yakogl: draws refused 0
T6S1R11: yk-record: 594b0201 00000001 00000000 00000000
T6S1R11: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 3118 ms
T6S1R12: deqp: summary: 248 cases begun, 248 with a result, 0 without
T6S1R12: osal(mali): restarts 0 (last by sched refusal 0, 0x0); tiler OOMs 0 grown, 0 with no chunk; heap 5 of 5 chunk(s); group running, memory not kept; CS stops refused 0
T6S1R12: yakogl: draws refused 0
T6S1R12: yk-record: 594b0201 00000001 00000000 00000000
T6S1R12: verdin_imx95: board: run over: PSCI SYSTEM_RESET at 42593 ms
```

Session: 2778 cases in `results.tsv`: 2731 Pass, 7 Fail, 34 NotSupported, 3 QualityWarning.

## Resets

Row status: 12 done. Each row is its own boot
(a PSCI reset at its end); a `boot_id` changed after every row. No other reset unless the table says so.

Raw records (the whole session console with host time, the run log) stay outside the tree.
