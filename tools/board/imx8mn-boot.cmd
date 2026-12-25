# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# imx8mn-boot.cmd - the U-Boot script of the i.MX 8M Nano EVK's standalone
# boot (docs/standalone-boot.md, "NXP i.MX 8M Nano EVK", the counted form).
# tools/board/imx8mn.sh compiles it with mkimage (u-boot-tools) at stage time
# into /boot.scr of the eMMC's FAT partition (U-Boot's mmc 2:1):
#   mkimage -A arm64 -O linux -T script -C none -n yakogl -d imx8mn-boot.cmd boot.scr
#
# /yakogl/left holds the boots left, one decimal digit and a newline. At '0'
# the script removes itself and U-Boot goes on to NXP's bsp_bootcmd (Linux).
# Every failure ends in "booting Linux" before the image starts: a script
# that returns lets bootcmd go on. Nothing here writes the environment (no
# saveenv): the count is a file. 0x6ff00000 is scratch inside the DRAM window
# 0x60000000..0x70000000, above the 4 MiB image of the runner's load address.
if fatload mmc 2:1 0x6ff00000 /yakogl/left 2; then
  setexpr.b yako_n *0x6ff00000
  if test ${yako_n} = 30; then
    echo yakogl: no boots left, removing boot.scr, booting Linux
    fatrm mmc 2:1 /boot.scr
  else
    setexpr.b yako_n ${yako_n} - 1
    mw.b 0x6ff00000 ${yako_n} 1
    if fatwrite mmc 2:1 0x6ff00000 /yakogl/left 2; then
      if fatload mmc 2:1 0x60000000 /yakogl/zephyr.bin; then
        echo yakogl: go 0x60000000
        dcache off
        icache off
        go 0x60000000
      fi
    fi
  fi
fi
echo yakogl: default used up or load failed, booting Linux
