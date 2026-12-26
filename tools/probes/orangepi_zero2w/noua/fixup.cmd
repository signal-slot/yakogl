# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# The Orange Pi Zero 2W's boot route without a console: the source of
# /boot/fixup.scr, the hook Armbian's boot script (boot-sun50i-next.cmd) runs
# on every boot after it loaded the devicetree and before it loads the kernel.
# README.md beside this file has the route, noua.sh installs it.
#
# Without a token and without a finished run it reads two registers and
# changes nothing. With a token (Linux sets it, noua.sh arm) it clears the
# token first, so the next boot is Linux whatever happens, then arms the
# watchdog, then starts the image. On the boot after that it adds a
# reserved-memory node for the log, which Linux reads through nvmem-rmem.
#
# The addresses are variables so that qemu_e2e.py can run this same file.

# the RTC's general-purpose words 4-7: the token, the run id, the script's
# status, the image's status
if test -z "${yk_gp4}"; then
	setenv yk_gp4 0x07000110
	setenv yk_gp5 0x07000114
	setenv yk_gp6 0x07000118
	setenv yk_gp7 0x0700011c
	# the watchdog: control, configuration, mode
	setenv yk_wctl 0x030090b0
	setenv yk_wcfg 0x030090b4
	setenv yk_wmod 0x030090b8
fi

setenv yk_mode 0
if itest.l *${yk_gp4} == 0x594b0001; then setenv yk_mode 1; fi
if itest.l *${yk_gp4} == 0x594b0002; then setenv yk_mode 2; fi
if itest.l *${yk_gp4} == 0x594b0003; then setenv yk_mode 3; fi

if test "${yk_mode}" != "0"; then
	mw.l ${yk_gp4} 0
	if itest.l *${yk_gp4} != 0; then
		echo "noua: the token does not clear, no run"
		setenv yk_mode 0
	fi
fi

if test "${yk_mode}" != "0"; then
	echo "noua: mode ${yk_mode}"
	mw.l ${yk_gp7} 0
	mw.l ${yk_gp6} 0x42000001
	# the region: this record, 16 KiB of a word, 16 KiB of its complement,
	# the image's two log zones emptied
	setexpr.l yk_run *${yk_gp5}
	setexpr.l yk_w 0x${yk_run} ^ 0xa5c30f69
	setexpr.l yk_n 0x${yk_w} ^ 0xffffffff
	mw.l 0x64000000 0 0xc000
	mw.l 0x64000004 0x${yk_run}
	mw.l 0x64000008 0x${yk_mode}
	mw.l 0x64004000 0x${yk_w} 0x1000
	mw.l 0x64008000 0x${yk_n} 0x1000
	mw.l 0x64000000 0x594b5542
	# 16 s, a restart, the system reset, on: it covers everything from here
	# to the image's own arming
	mw.l ${yk_wmod} 0xb0
	mw.l ${yk_wctl} 0x14af
	mw.l ${yk_wcfg} 0x1
	mw.l ${yk_wmod} 0xb1
	mw.l ${yk_gp6} 0x42000002
	setenv yk_ok 1
	if test "${yk_mode}" = "1"; then
		setenv yk_ok 0
		if load ${devtype} ${devnum} 0x40200000 ${prefix}yakogl/zephyr.bin; then
			setenv yk_ok 1
			mw.l 0x6400000c 0x${filesize}
			mw.l ${yk_gp6} 0x42000003
		fi
	fi
	if test "${yk_ok}" = "1"; then
		# read 16 MiB: the region leaves the data caches for the DRAM
		crc32 0x66000000 0x1000000
		mw.l ${yk_gp6} 0x42000004
		if test "${yk_mode}" = "1"; then go 0x40200000; fi
		if test "${yk_mode}" = "2"; then reset; fi
		if test "${yk_mode}" = "3"; then sleep 40; fi
		# still here: the image returned, or no reset came
		mw.l ${yk_gp6} 0x420000e2
	else
		mw.l ${yk_gp6} 0x420000e1
	fi
	mw.l ${yk_wmod} 0
fi

# a run is on record until noua.sh clears it: count this boot, show the region
setexpr.l yk_t *${yk_gp6}
setexpr.l yk_k 0x${yk_t} \& 0xff000000
if itest.l 0x${yk_k} == 0x42000000; then
	setexpr.l yk_t 0x${yk_t} + 0x100
	mw.l ${yk_gp6} 0x${yk_t}
	fdt mknode /reserved-memory yakogl-noua@64000000
	fdt set /reserved-memory/yakogl-noua@64000000 compatible nvmem-rmem
	fdt set /reserved-memory/yakogl-noua@64000000 reg <0x0 0x64000000 0x0 0x30000>
	fdt set /reserved-memory/yakogl-noua@64000000 no-map
fi
