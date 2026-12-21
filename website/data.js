// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
//
// The boards the website shows, in one place. The pages render from this
// object (site.js). It holds no run result: no count, score or commit of a
// run. A board result exists only as its slice directory under
// tools/cts/log/, and the state command below prints the current state.
//
// Below the assignment the object is strict JSON (tools/website-check.sh
// parses it with Python's json module): double quotes, no comments, no
// trailing commas.
//
// boards[]:
//   id        the board id the slices use (slice.txt "board=")
//   name      the board's name; short is its short form
//   url       the vendor's page for the board
//   soc, gpu  what the board carries
//   storage   what the image boots from, or where it stands
//   support   "supported" | "wip"
//   note      what a reader must know about the board (optional)
//   record    where the board's records are: tools/cts/log/
//   state     the command that prints the board's current state
window.YAKOGL_DATA = {
  "repo": "https://github.com/signal-slot/yakogl",
  "boards": [
    {
      "id": "am62p",
      "name": "Toradex Verdin AM62P",
      "short": "AM62P",
      "url": "https://www.toradex.com/computer-on-modules/verdin-arm-family/ti-am62p",
      "soc": "TI AM62P",
      "gpu": "Imagination PowerVR BXS-4-64",
      "feature": "gpu-powervr",
      "zephyrBoard": "verdin_am62p/am62p54/a53",
      "glTestSample": "gl_test",
      "panel": "1024x600",
      "storage": "eMMC (U-Boot)",
      "support": "supported",
      "record": "tools/cts/log/",
      "state": "python3 -I tools/cts/slices.py state --board am62p"
    },
    {
      "id": "imx8mp",
      "name": "Toradex Verdin iMX8M Plus",
      "short": "i.MX8MP",
      "url": "https://www.toradex.com/computer-on-modules/verdin-arm-family/nxp-imx-8m-plus",
      "soc": "NXP i.MX 8M Plus",
      "gpu": "Vivante GC7000UL",
      "feature": "gpu-vivante",
      "zephyrBoard": "verdin_imx8mp/mimx8ml8/a53",
      "glTestSample": "gl_test",
      "panel": "1280x800",
      "storage": "eMMC (U-Boot)",
      "support": "supported",
      "note": "Later records of this SoC and GPU were measured on the Armadillo-X2.",
      "record": "tools/cts/log/",
      "state": "python3 -I tools/cts/slices.py state --board imx8mp"
    },
    {
      "id": "pi4",
      "name": "Raspberry Pi 4",
      "short": "Pi 4",
      "url": "https://www.raspberrypi.com/products/raspberry-pi-4-model-b/",
      "soc": "Broadcom BCM2711",
      "gpu": "Broadcom V3D 4.2",
      "feature": "gpu-v3d",
      "zephyrBoard": "rpi_4b",
      "glTestSample": "gl_test",
      "panel": "1920x720",
      "storage": "SD card (firmware)",
      "support": "supported",
      "record": "tools/cts/log/",
      "state": "python3 -I tools/cts/slices.py state --board pi4"
    },
    {
      "id": "imx95",
      "name": "Toradex Verdin iMX95",
      "short": "iMX95",
      "url": "https://www.toradex.com/computer-on-modules/verdin-arm-family/nxp-imx95",
      "soc": "NXP i.MX 95",
      "gpu": "Arm Mali-G310",
      "storage": "eMMC (the module's own U-Boot)",
      "support": "wip",
      "note": "Work in progress: it does not meet the support gate yet.",
      "record": "tools/cts/log/",
      "state": "python3 -I tools/cts/slices.py state --board imx95"
    },
    {
      "id": "t6",
      "name": "FriendlyElec NanoPC-T6",
      "short": "NanoPC-T6",
      "url": "https://wiki.friendlyelec.com/wiki/index.php/NanoPC-T6",
      "soc": "Rockchip RK3588",
      "gpu": "Arm Mali-G610",
      "storage": "started from the board's Linux",
      "support": "wip",
      "note": "Work in progress: the image is started from the board's Linux; booting from its own storage has not run.",
      "record": "tools/cts/log/",
      "state": "python3 -I tools/cts/slices.py state --board t6"
    },
    {
      "id": "x2",
      "name": "Atmark Techno Armadillo-X2",
      "short": "Armadillo-X2",
      "url": "https://armadillo.atmark-techno.com/armadillo-x2",
      "soc": "NXP i.MX 8M Plus",
      "gpu": "Vivante GC7000UL",
      "storage": "eMMC (U-Boot)",
      "support": "supported",
      "note": "The same SoC and GPU as the Verdin iMX8M Plus, a second board for the Vivante back end. The image boots once from the eMMC through the board's own U-Boot; the next boot is Armadillo Base OS again.",
      "record": "tools/cts/log/",
      "state": "python3 -I tools/cts/slices.py state --board x2"
    },
    {
      "id": "mp2",
      "name": "STM32MP257F-DK",
      "short": "STM32MP257F-DK",
      "url": "https://www.st.com/en/evaluation-tools/stm32mp257f-dk.html",
      "soc": "ST STM32MP257F",
      "gpu": "Vivante GCNANOULTRA31",
      "storage": "not run yet",
      "support": "wip",
      "note": "Work in progress: board files and a GPU identity probe are in the tree.",
      "record": "tools/cts/log/",
      "state": "python3 -I tools/cts/slices.py state --board mp2"
    },
    {
      "id": "pi5",
      "name": "Raspberry Pi 5",
      "short": "Pi 5",
      "url": "https://www.raspberrypi.com/products/raspberry-pi-5/",
      "soc": "Broadcom BCM2712",
      "gpu": "Broadcom V3D 7.1",
      "storage": "not run yet",
      "support": "wip",
      "note": "Work in progress: probe images have run on the board; no display of our own yet.",
      "record": "tools/cts/log/",
      "state": "python3 -I tools/cts/slices.py state --board pi5"
    }
  ]
};
