# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# imx8mn-boot.cmd - the U-Boot script of the i.MX 8M Nano EVK's standalone
# boot (docs/standalone-boot.md, "NXP i.MX 8M Nano EVK", the counted form).
# tools/board/imx8mn.sh writes its image header with tools/board/uimage.py at stage time
# into /boot.scr of the eMMC's FAT partition (U-Boot's mmc 2:1):
#   python3 -I tools/board/uimage.py -A arm64 -O linux -T script -C none -n yakogl -d imx8mn-boot.cmd boot.scr
#
# /yakogl/left, written by `imx8mn.sh stage`, holds the boots left as two
# decimal digits, in one of two forms:
#   "LL\n"      the single-image form: LL boots of the image, no selector
#   "LL/NN\n"   the table form: a table of NN entries (01..99), LL of them
#               left; this boot runs entry NN - LL (0 first, NN - 1 last)
# At "00" the script removes itself and U-Boot goes on to NXP's
# bsp_bootcmd (Linux): the last entry's boot is followed by NXP's image.
#
# The table form gives the image its entry through the SNVS LPGPR selector
# (driver/zephyr/lib/board/imx8mp/gc_result.c, result_map): w0 = 0 and
# w1 = 0x5345 << 16 | entry, in the record's layout with
# CONFIG_GC_COMMON_RESULT_SNVS_KEEP_LPGPR0 (w0 in LPGPR1, w1 in LPGPR2;
# LPGPR0 is never written). The previous boot's record stays in those
# registers across the reset, so both words are written before every go
# and read back; an image built without KEEP_LPGPR0 reads w0 from LPGPR0,
# sees no selector and runs its default, never another entry.
#
# Each boot, in this order, and every failure ends in "booting Linux" before
# the image starts (a script that returns lets bootcmd go on): read left,
# check its digits, at "00" remove boot.scr; in the table form write the
# selector and read it back; write left with one boot less and read it back
# (the byte that changed must be on the partition before the image runs);
# load the image; go. Nothing here writes the environment (no saveenv): the
# count is a file, and setexpr's variables live in RAM only.
#
# The addresses, in this one place. Scratch is inside the DRAM window
# 0x60000000..0x70000000, above the image at its load address (the image
# must end below 0x6ff00000; the runner's window check allows 256 MiB).
# SNVS_HP is at 0x30370000 on the i.MX 8M Nano as on the 8M Plus (LPGPR0..3
# at +0x90..+0x9c); that U-Boot can write and read back LPGPR1..2 on this
# board is read by the first-light2 session, and the read-back below refuses
# the go when it cannot.
setexpr yako_img 0x60000000
setexpr yako_left 0x6ff00000
setexpr yako_back 0x6ff00100
setexpr yako_sel_w0 0x30370094
setexpr yako_sel_w1 0x30370098
setexpr yako_ok 0
setexpr yako_tab 0
mw.b ${yako_left} 0 8
if fatload mmc 2:1 ${yako_left} /yakogl/left 6; then
  setexpr yako_ok 1
fi
if test ${yako_ok} = 1; then
  setexpr yako_a ${yako_left} + 1
  setexpr.b yako_lt *${yako_left}
  setexpr.b yako_lu *${yako_a}
  setexpr yako_a ${yako_left} + 2
  setexpr.b yako_sep *${yako_a}
  setexpr yako_c ${yako_lt} - 30
  setexpr yako_c ${yako_c} / a
  setexpr yako_d ${yako_lu} - 30
  setexpr yako_d ${yako_d} / a
  if test ${yako_c}${yako_d} != 00; then
    echo yakogl: /yakogl/left does not start with two digits
    setexpr yako_ok 0
  fi
fi
if test ${yako_ok} = 1; then
  setexpr yako_sz 3
  if test ${yako_sep} = 2f; then
    setexpr yako_tab 1
    setexpr yako_sz 6
  else
    if test ${yako_sep} != a; then
      echo yakogl: /yakogl/left is neither LL nor LL/NN
      setexpr yako_ok 0
    fi
  fi
fi
if test ${yako_ok} = 1; then
  if test ${yako_lt}${yako_lu} = 3030; then
    echo yakogl: no boots left, removing boot.scr, booting Linux
    fatrm mmc 2:1 /boot.scr
    setexpr yako_ok 0
  fi
fi
if test ${yako_ok} = 1; then
  if test ${yako_tab} = 1; then
    setexpr yako_a ${yako_left} + 3
    setexpr.b yako_nt *${yako_a}
    setexpr yako_a ${yako_left} + 4
    setexpr.b yako_nu *${yako_a}
    setexpr yako_a ${yako_left} + 5
    setexpr.b yako_nl *${yako_a}
    setexpr yako_c ${yako_nt} - 30
    setexpr yako_c ${yako_c} / a
    setexpr yako_d ${yako_nu} - 30
    setexpr yako_d ${yako_d} / a
    if test ${yako_c}${yako_d}${yako_nl} != 00a; then
      echo yakogl: /yakogl/left has no two-digit entry count
      setexpr yako_ok 0
    fi
  fi
fi
if test ${yako_ok} = 1; then
  if test ${yako_tab} = 1; then
    setexpr yako_l ${yako_lt} - 30
    setexpr yako_l ${yako_l} * a
    setexpr yako_l ${yako_l} + ${yako_lu}
    setexpr yako_l ${yako_l} - 30
    setexpr yako_n ${yako_nt} - 30
    setexpr yako_n ${yako_n} * a
    setexpr yako_n ${yako_n} + ${yako_nu}
    setexpr yako_n ${yako_n} - 30
    setexpr yako_i ${yako_n} - ${yako_l}
    setexpr yako_c ${yako_i} / 64
    if test ${yako_c} != 0; then
      echo yakogl: /yakogl/left has more boots left than entries
      setexpr yako_ok 0
    fi
  fi
fi
if test ${yako_ok} = 1; then
  if test ${yako_tab} = 1; then
    setexpr yako_sel ${yako_i} + 53450000
    mw.l ${yako_sel_w0} 0
    mw.l ${yako_sel_w1} ${yako_sel}
    setexpr.l yako_r0 *${yako_sel_w0}
    setexpr.l yako_r1 *${yako_sel_w1}
    if test ${yako_r0}/${yako_r1} = 0/${yako_sel}; then
      echo yakogl: entry 0x${yako_i} selector 0x${yako_sel}
    else
      echo yakogl: the selector did not read back from SNVS LPGPR1..2
      setexpr yako_ok 0
    fi
  fi
fi
if test ${yako_ok} = 1; then
  if test ${yako_lu} = 30; then
    setexpr.b yako_lu 39
    setexpr.b yako_lt ${yako_lt} - 1
  else
    setexpr.b yako_lu ${yako_lu} - 1
  fi
  mw.b ${yako_left} ${yako_lt} 1
  setexpr yako_a ${yako_left} + 1
  mw.b ${yako_a} ${yako_lu} 1
  setexpr yako_ok 0
  if fatwrite mmc 2:1 ${yako_left} /yakogl/left ${yako_sz}; then
    mw.b ${yako_back} 0 8
    if fatload mmc 2:1 ${yako_back} /yakogl/left 6; then
      setexpr.b yako_r0 *${yako_back}
      setexpr yako_a ${yako_back} + 1
      setexpr.b yako_r1 *${yako_a}
      if test ${yako_r0}${yako_r1} = ${yako_lt}${yako_lu}; then
        setexpr yako_ok 1
      fi
    fi
  fi
  if test ${yako_ok} = 0; then
    echo yakogl: /yakogl/left did not read back as written
  fi
fi
if test ${yako_ok} = 1; then
  if fatload mmc 2:1 ${yako_img} /yakogl/zephyr.bin; then
    echo yakogl: go 0x${yako_img}
    dcache off
    icache off
    go ${yako_img}
  fi
fi
echo yakogl: default used up or load failed, booting Linux
