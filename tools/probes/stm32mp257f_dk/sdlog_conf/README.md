# sdlog_conf -- the SD console channel for the STM32MP257F-DK

`sdlog.conf` is a Kconfig fragment. It turns on `CONFIG_YAKOGL_RAMLOG` and
`CONFIG_YAKOGL_STM32MP2_SDLOG`: the image copies its printk RAM ring to raw
sectors of the boot card before its PSCI reset, and the host reads them back
over ssh. The ring is 1 MiB at `0xc0000000`, the card range starts at sector
10485760. The reasons for each value are in the fragment's comments.

The ring lies outside the load window `0xa0000000..0xb0000000`, outside the
32 MiB framebuffer at `0xb0000000` of the gl_test and probe overlays, outside
glmark2's carve-out and framebuffer (`0xb0000000..0xbfffffff`) and below
gpu-reserved at `0xfa800000`.

Add it to a build with `-DEXTRA_CONF_FILE=<yakogl>/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf`
after the `--`. `<yakogl>` is the checkout; `ZEPHYR_WS` is the west workspace
(`tools/setup-gate-host.sh`).

```sh
mods=$(PATH="$ZEPHYR_WS/.venv/bin:$PATH" tools/cts/zephyr-modules.sh "$ZEPHYR_WS")
SDLOG=$PWD/tools/probes/stm32mp257f_dk/sdlog_conf/sdlog.conf
```

mp2_hello:

```sh
(cd "$ZEPHYR_WS" && PATH="$ZEPHYR_WS/.venv/bin:$PATH" ZEPHYR_BASE="$ZEPHYR_WS/zephyr" \
  west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 \
    -d "$PWD/build/mp2_hello_sdlog" "$PWD/tools/probes/stm32mp257f_dk/mp2_hello" -- \
    "-DZEPHYR_MODULES=$mods" "-DYAKOGL_DIR=$PWD" -DYAKOGL_WERROR=ON \
    "-DEXTRA_CONF_FILE=$SDLOG")
```

gl_test (the first-run build line of `driver/samples/zephyr/gl_test/README.md`):

```sh
west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d build/gl_test_mp2_sdlog \
    driver/samples/zephyr/gl_test -- "-DZEPHYR_MODULES=$mods" "-DYAKOGL_DIR=$PWD" \
    -DYAKOGL_WERROR=ON -DCONFIG_GL_TEST_MP2_SET_HEAD=y "-DEXTRA_CONF_FILE=$SDLOG"
```

dEQP (stage 1 first, as `driver/samples/zephyr/deqp/README.md` says; add the
case or shard conf as that README does, several files as
`-DEXTRA_CONF_FILE="$SDLOG;<shard>.conf"`):

```sh
west build -p always -b stm32mp257f_dk/stm32mp257fxx/a35 -d build/deqp_mp2_sdlog \
    driver/samples/zephyr/deqp -- "-DZEPHYR_MODULES=$mods" -DYAKOGL_WERROR=ON \
    -DDEQP_SRC=$DEPS/deqp-stage1-stm32mp2/cts -DDEQP_BUILD=$DEPS/deqp-stage1-stm32mp2/build \
    -DCONFIG_DEQP_CASE='"dEQP-GLES2.functional.prerequisite.*"' "-DEXTRA_CONF_FILE=$SDLOG"
```

The glmark2 image has its own carve-out overlay and is not covered here.
