# SPDX-License-Identifier: Apache-2.0
# SPDX-FileCopyrightText: 2026 Signal Slot, Inc.
#
# tools/board/pi5.sh - the Raspberry Pi 5 (BCM2712, V3D 7.1), on the tryboot
# backend (tools/board/lib/tryboot.sh), for tools/board.sh: its facts
# (hook_pi5_facts) and its own steps and functions. SOURCE it: board.sh
# sources every tools/board/*.sh after the arguments; at the top level it only
# defines functions and sets its own variables.

# hook_pi5_facts: what differs on this board from board.sh's defaults
hook_pi5_facts() {
    # The Raspberry Pi 5 (BCM2712, V3D 7.1): the pi4's tryboot sequence with the
    # three differences of docs/notes/pre-study-rpi5.md section 4: tryboot.txt
    # always names our file (kernel=; the firmware's own default is
    # kernel_2712.img), no arm_64bit (ignored there), no start4.elf/fixup4.dat.
    BOOTS="tryboot"
    NB_MMC=-
    # Zephyr's rpi_5 links sram0 at 0x200000 (bcm2712.dtsi); the window ends at
    # the largest rpi_5 overlay's (none exists yet: the Pi 4's 256 MiB, 0x10000000
    # at 0x200000). Whether the firmware loads a kernel= image there is U6,
    # answered by the D1 run, not by this file.
    # The load window is 288 MiB (0x12000000 from 0x200000, to 0x12200000): the
    # size of the glmark2 overlay's sram0 and of a dEQP tree image
    # (docs/notes/rpi5-deqp-glmark2.md section 3); the gl_test and probe images
    # are smaller and pass the same check.
    YAKO_ADDR=0x200000; LOAD_END=0x12200000
    MARKER='board: PM watchdog resets'   # driver/zephyr/lib/board/rpi4/rpi_wdog.c, built for the Pi 5 with the same literal
    NB_WATCHDOG="the PM watchdog"
    RESET_RE='GPU reset (recovery'
    # the Pi 4 samples' end lines and every tools/probes/rpi_5 probe's (its
    # README's table): rpi5_hello's count, rpi5_dtb's and rpi5_ident's done or
    # FAIL, rpi5_clear's and rpi5_triangle's v3d_clear / v3d_triangle verdict,
    # rpi5_tfu's v3d_tfu verdict, rpi5_tex's v3d_tex and v3d_cube verdicts (a
    # FAIL of either ends the run; the PASS lines do not, rpi5_tex's own done
    # or FAIL does), rpi5_mbox's, rpi5_dispregs's and rpi5_dlmap's done or FAIL,
    # rpi5_scanout16's and
    # rpi5_scanout32's PASS or FAIL (the 'feeding stopped, reset expected'
    # line after each is the watchdog's tail, not an end), rpi5_wdog's FAIL
    # (its pass is the reset itself: the console goes quiet, so that run ends
    # at RUN_BOUND)
    # The end of a dEQP image's capture is its last line: the record's
    # 'v3d_deqp: build B DONE|STOPPED ...', or after an INCOMPLETE record the
    # closing 'v3d_deqp: build B INCOMPLETE END (...)' (v3d_board.c
    # take_closing), which comes after the case lines that follow the
    # INCOMPLETE record; ending on the INCOMPLETE record cut those cases off.
    END_RE_DEFAULT='^(deqp: summary: |v3d_deqp: build [^ ]+ (DONE|STOPPED|INCOMPLETE END)|v3d_gl_test RECORD end|v3d_clear: (PASS|FAIL)|v3d_triangle: (PASS|FAIL)|v3d_tfu: (PASS|FAIL)|v3d_tex: FAIL|v3d_cube: FAIL|rpi5_tex: (done|FAIL)|rpi5_cube_ours: (done|FAIL)|v3d_gl_test: FAIL|rpi5_hello: counted |rpi5_(dtb|ident): (done|FAIL)|rpi5_mbox: (done|FAIL)|rpi5_(dispregs|dlmap): (done|FAIL)|rpi5_scanout(16|32): (PASS|FAIL)|rpi5_wdog: FAIL)'
    LEGACY_RE=$END_RE_DEFAULT
    # The console file mode's end (console_file_wait): two lines of the end
    # expression are not the image's last line. A dEQP image prints its record
    # screen after 'deqp: summary:' (it ends on 'v3d_deqp: build B DONE|...',
    # or after an INCOMPLETE record on 'v3d_deqp: build B INCOMPLETE END ...'),
    # a glmark2 image its list, its yk-record line and board_finish's lines
    # after 'glmark2: score N:' (it ends on 'glmark2: PASS|FAIL'). A console
    # with a line of PI5_FILE_EARLY_RE is whole when PI5_FILE_LAST_RE is in it.
    PI5_FILE_EARLY_RE='^(deqp: summary: |glmark2: score [0-9]+: )'
    PI5_FILE_LAST_RE='^(v3d_deqp: build [^ ]+ (DONE|STOPPED|INCOMPLETE END)|glmark2: (PASS|FAIL))'
    BOARD_HOST=${BOARD_HOST:-${PI5_HOST:-}}
    BOARD_UART=${BOARD_UART:-${PI5_UART:-}}
    # BOARD_CONSOLE_LOG: the console file mode without BOARD_UART (header)
    if [ -n "${BOARD_CONSOLE_LOG:-}" ]; then BOARD_UART="file:$BOARD_CONSOLE_LOG"; fi
    UART_VAR=PI5_UART
    BOARD_END_RE=${BOARD_END_RE:-}
    # no HDMI timings: cmdline.txt carries video= for the capture device, and
    # the pi4's hdmi_timings lines are not written (nor required)
    BOARD_HDMI_TIMINGS=
    # Bounds. Measured 2026-11-06: a reboot to ssh is ~150 s (kernel 11 s, user
    # space 98 s, plus the firmware); RUN_BOUND is the image's own end (the pi4's
    # 420 s); RETURN_BOUND 420 is that 150 s with the pi4's 300 s margin added
    # again, because a slow SD bridge (0.4 MB/s writes) stretches the first
    # boot after an image that did not finish cleanly.
    RUN_BOUND_DEFAULT=420; RETURN_BOUND_DEFAULT=420
    TREE_RETRIES_DEFAULT=0
}
