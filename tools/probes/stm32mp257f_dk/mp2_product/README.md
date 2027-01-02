<!-- SPDX-License-Identifier: Apache-2.0 -->
<!-- SPDX-FileCopyrightText: 2026 Signal Slot, Inc. -->
# mp2_product

The shape of a product image for the STM32MP257F-DK's standalone default
(plan #362, issues #7 and #1281; `docs/notes/stm32mp257f-dk-standalone.md`
section 6). BL2 starts the IWDG before U-Boot, and OP-TEE serves it over SMC
(`arm,smc-wdt`, function id 0xbc000000, 32 s). Nothing pets it after
`go 0xa0000000`, so an image that runs indefinitely must refresh it itself,
and only while it is healthy. This image does that through
`driver/rust/src/soc/stm32mp2/smc_wdt_refresh.rs` (C ABI in
`../mp2_wdt/src/mp2_wdtr.h`), and it carries the product watchdog marker
that `default <image> forever` requires.

Like `mp2_wdt`, it turns the board layer's own watchdog off
(`CONFIG_YAKOGL_STM32MP2_WDOG=n`), so the image is the watchdog's only
client.

## What it does

1. Prints its banner and its lifetime.
2. `yd_mp2_wdtr_init(0xbc000000, 32)` sends INIT, SET_TIMEOUT 32, ENABLE 1
   and PET. If any of them is refused, it prints a FAIL line and resets
   through PSCI at once.
3. Prints the marker line `mp2_wdtr: product refresh armed: ...`.
4. Starts the heartbeat, a `k_timer` that advances a counter every
   `CONFIG_MP2_PRODUCT_HEARTBEAT_MS` (1000 ms).
5. In the main loop, every `CONFIG_MP2_PRODUCT_PET_S` (5 s), it PETs only if
   the heartbeat moved since the previous PET. If the heartbeat stalls or the
   main loop stops, the PETs stop. OP-TEE then panics about 27 s after the
   last PET, and the IWDG resets the SoC about 5 s after that. A real
   product puts its own health condition here.
6. Prints one `alive` line a minute.
7. With `CONFIG_MP2_PRODUCT_LIFETIME_S` set (120 s by default), it does a
   PSCI SYSTEM_RESET at that much uptime (`mp2_product lifetime over`).

## The lifetime: counted runs and products

`CONFIG_MP2_PRODUCT_LIFETIME_S` defaults to 120. A counted
`default <image> N` of this build therefore ends each boot in a reset, the
product script counts down, and after N boots the board is back in
OpenSTLinux by itself.

**A real product sets `CONFIG_MP2_PRODUCT_LIFETIME_S=0`.** Then the image
never resets by itself and runs for as long as the heartbeat holds. **Only
`default <image> forever` with `BOARD_PERSON_PRESENT=1` may carry such an
image.** Under a counted default it would never reset, so the count would
never run out and the board would be stranded. The runner, and
`tools/mp2s_image_check.py --require-bounded`, refuse it there by the
lifetime marker below.

This lifetime is the image's own. The board layer has another,
`CONFIG_YAKOGL_STM32MP2_LIFETIME_S`, and `Kconfig` makes it follow:

| `CONFIG_MP2_PRODUCT_LIFETIME_S` | the layer's | what resets the image |
|---|---|---|
| 1 to 3599 (default 120) | 3600 | its own lifetime; the layer's is only the backstop |
| 0 | 0 | nothing but the watchdog, a fatal error or a refused INIT |

A build assert refuses 0 in only one of the two, and a product lifetime that is
not below the layer's. The layer takes 0 only from an image that selects
`CONFIG_YAKOGL_STM32MP2_PRODUCT_WDOG`, as this one's `Kconfig` does because
`src/main.c` arms and refreshes the watchdog itself. Every other image needs
5 to 3600.

## The marker

The product watchdog marker is the literal

```
mp2_wdtr: product refresh armed
```

(`MP2_PRODUCT_WDT_MARKER` in `src/main.c`). The image prints it once INIT has
succeeded, so it is both in the file and in the console record. The runner
checks the file before `forever`:

```
tools/mp2s_image_check.py <image> --free-bytes <bootfs free> \
  --require-marker 'mp2_wdtr: product refresh armed'
```

A product image of its own carries the same literal only if it refreshes
the watchdog as this one does.

## The lifetime marker

The image also carries a constant string (`s_lifetime_marker` in
`src/main.c`, marked `__used` and printed once at start, so the linker's section
garbage collection keeps it) whose exact bytes are

```
yakogl-lifetime-s=<N>\0
```

where `<N>` is `CONFIG_MP2_PRODUCT_LIFETIME_S` in decimal and no other
byte follows but the NUL: `yakogl-lifetime-s=120` for the default build,
`yakogl-lifetime-s=0` for the indefinite product build. The board layer
(`stm32mp2.c`) embeds `yakogl-lifetime-s=0` too when its own lifetime is 0, and
no marker otherwise. An image with 0 in only one of the two places therefore
still carries a 0 and is refused under a count. A host checker
reads it from the file, for example
`grep -a -o 'yakogl-lifetime-s=[0-9]*' zephyr.bin`.

## What it prints

The default build (`LIFETIME_S=120`) has run on the board, as a one-shot and
as a counted default of 1: the slice
`tools/cts/log/2027-01-02-mp2-standalone-debb1a2c-wdt/` (runs B and C of
`console.txt`). The lines below are those runs', with `...` for the ones
left out.

```
MP2:A EL2
...
mp2: no watchdog armed by this image; PSCI SYSTEM_RESET at 3600 s of uptime at the latest
*** Booting Zephyr OS build ... ***
mp2_product: build <git describe>
mp2_product: yakogl-lifetime-s=120
mp2_product: stm32mp257f_dk, console usart2 at 115200 baud, image at 0xa0000000, timer <CNTFRQ> Hz
mp2_product: PSCI version 0x10001, lifetime 120 s (PSCI SYSTEM_RESET), layer's at 3600000 ms
mp2_product: fid 0xbc000000, timeout 32 s, PET every 5 s while the heartbeat (1000 ms) advances
mp2_wdtr: product refresh armed: bounds 0..131 s, timeout 32 s
mp2_product: alive t=60 heartbeat=60 pets=12 left=32
mp2: mp2_product lifetime over: PSCI SYSTEM_RESET at 120000 ms
(TF-A, OP-TEE, U-Boot: the next boot of the default, or ST's Linux)
```

The `LIFETIME_S=0` build has not been run. With it the layer's line reads `mp2: yakogl-lifetime-s=0: no
lifetime reset; the image arms and refreshes OP-TEE's watchdog itself`, the
`PSCI version` line reads `no lifetime of its own (product build), none of the
layer's`, and the `alive` lines continue. A
`heartbeat stalled at <n> t=<s>, not petting` line means the health
condition failed, and the IWDG resets the board about 32 s after the last
PET.

## Build

With a west workspace in `ZEPHYR_WS` (`tools/setup-gate-host.sh`), run from
the repository root:

```
mods=$(PATH="$ZEPHYR_WS/.venv/bin:$PATH" tools/cts/zephyr-modules.sh "$ZEPHYR_WS")
(cd "$ZEPHYR_WS" && PATH="$ZEPHYR_WS/.venv/bin:$PATH" ZEPHYR_BASE="$ZEPHYR_WS/zephyr" \
  west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 \
    -d "$PWD/build/zephyr-werror/mp2_product" "$PWD/tools/probes/stm32mp257f_dk/mp2_product" -- \
    "-DZEPHYR_MODULES=$mods" "-DYAKOGL_DIR=$PWD" -DYAKOGL_WERROR=ON)
```

The image is `build/zephyr-werror/mp2_product/zephyr/zephyr.bin`, linked and
run at 0xa0000000. To build the product form, add
`-DCONFIG_MP2_PRODUCT_LIFETIME_S=0` after the `--`; the layer's lifetime
becomes 0 with it.

## Running it

Its runs go through the standalone runner (`tools/board-stm32mp2-standalone.sh`,
plan #362): `default <image> N` with the 120 s build, or `forever` with
`BOARD_PERSON_PRESENT=1`. It does not print the one-shot runner's
`gc_wdog_arm: armed` marker, so a one-shot of it by
`tools/board-stm32mp2.sh run` needs `MP2_NO_WATCHDOG=1`, as the recorded
one-shot had. `forever` has not been run.
